use std::{
    collections::VecDeque,
    num::NonZeroU8,
    ops::AddAssign,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use super::living::LivingEntity;
use super::{
    Entity, EntityBase, EntityId, NBTStorage,
    combat::{self, AttackType, player_attack_sound},
    effect::Effect,
    hunger::HungerManager,
    item::ItemEntity,
};
use crate::{
    block,
    command::{client_suggestions, dispatcher::CommandDispatcher},
    data::op_data::OPERATOR_CONFIG,
    net::{Client, PlayerConfig},
    plugin::player::{
        player_change_world::PlayerChangeWorldEvent,
        player_gamemode_change::PlayerGamemodeChangeEvent, player_teleport::PlayerTeleportEvent,
    },
    server::Server,
    world::World,
};
use crate::{error::PumpkinError, net::GameProfile};
use async_trait::async_trait;
use crossbeam::atomic::AtomicCell;
use pumpkin_config::{BASIC_CONFIG, advanced_config};
use pumpkin_data::{
    block::BlockState,
    damage::DamageType,
    entity::{EffectType, EntityStatus, EntityType},
    item::Operation,
    particle::Particle,
    sound::{Sound, SoundCategory},
};
use pumpkin_inventory::player::{
    PlayerInventory, SLOT_BOOT, SLOT_CRAFT_INPUT_END, SLOT_CRAFT_INPUT_START, SLOT_HELM,
    SLOT_HOTBAR_END, SLOT_INV_START, SLOT_OFFHAND,
};
use pumpkin_macros::send_cancellable;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
use pumpkin_protocol::client::play::CSetHeldItem;
use pumpkin_protocol::{
    IdOr, RawPacket, ServerPacket,
    client::play::{
        CAcknowledgeBlockChange, CActionBar, CChunkBatchEnd, CChunkBatchStart, CCombatDeath,
        CDisguisedChatMessage, CGameEvent, CKeepAlive, CParticle, CPlayDisconnect,
        CPlayerAbilities, CPlayerInfoUpdate, CPlayerPosition, CRespawn, CSetExperience, CSetHealth,
        CStopSound, CSubtitle, CSystemChatMessage, CTeleportEntity, CTitleText, CUnloadChunk,
        CUpdateMobEffect, GameEvent, MetaDataType, PlayerAction,
    },
    codec::identifier::Identifier,
    ser::packet::Packet,
    server::play::{
        SChatCommand, SChatMessage, SChunkBatch, SClientCommand, SClientInformationPlay,
        SClientTickEnd, SCommandSuggestion, SConfirmTeleport, SInteract, SPickItemFromBlock,
        SPickItemFromEntity, SPlayerAbilities, SPlayerAction, SPlayerCommand, SPlayerInput,
        SPlayerPosition, SPlayerPositionRotation, SPlayerRotation, SSetCreativeSlot, SSetHeldItem,
        SSetPlayerGround, SSwingArm, SUpdateSign, SUseItem, SUseItemOn,
    },
};
use pumpkin_protocol::{
    client::play::CSoundEffect,
    server::play::{
        SCloseContainer, SCookieResponse as SPCookieResponse, SPlayPingRequest, SPlayerLoaded,
    },
};
use pumpkin_protocol::{client::play::CUpdateTime, codec::var_int::VarInt};
use pumpkin_protocol::{
    client::play::Metadata,
    server::play::{SClickContainer, SKeepAlive},
};
use pumpkin_util::{
    GameMode,
    math::{
        boundingbox::BoundingBox, experience, position::BlockPos, vector2::Vector2,
        vector3::Vector3,
    },
    permission::PermissionLvl,
    text::TextComponent,
};
use pumpkin_world::{cylindrical_chunk_iterator::Cylindrical, item::ItemStack, level::SyncChunk};
use tokio::{sync::Mutex, task::JoinHandle};

enum BatchState {
    Initial,
    Waiting,
    Count(u8),
}

pub struct ChunkManager {
    chunks_per_tick: usize,
    chunk_queue: VecDeque<(Vector2<i32>, SyncChunk)>,
    batches_sent_since_ack: BatchState,
}

impl ChunkManager {
    #[must_use]
    pub fn new(chunks_per_tick: usize) -> Self {
        Self {
            chunks_per_tick,
            chunk_queue: VecDeque::new(),
            batches_sent_since_ack: BatchState::Initial,
        }
    }

    pub fn handle_acknowledge(&mut self, chunks_per_tick: f32) {
        self.batches_sent_since_ack = BatchState::Count(0);
        if chunks_per_tick.is_finite() {
            self.chunks_per_tick = chunks_per_tick.ceil().clamp(1., 64.) as usize;
        }
    }

    pub fn retain_visible(&mut self, area: &Cylindrical) {
        self.chunk_queue
            .retain(|(p, _)| area.is_within_distance(p.x, p.z));
    }
    pub fn push_chunk(&mut self, position: Vector2<i32>, chunk: SyncChunk) {
        self.chunk_queue.push_back((position, chunk));
    }

    #[must_use]
    pub fn can_send_chunk(&self) -> bool {
        let state_available = match self.batches_sent_since_ack {
            BatchState::Count(count) => {
                count
                    < pumpkin_config::advanced_config()
                        .performance
                        .max_unacked_chunk_batches
            }
            BatchState::Initial => true,
            BatchState::Waiting => false,
        };

        state_available && !self.chunk_queue.is_empty()
    }

    pub fn next_chunk(&mut self) -> Box<[(Vector2<i32>, SyncChunk)]> {
        let chunk_size = self.chunk_queue.len().min(self.chunks_per_tick).min(
            pumpkin_config::advanced_config()
                .performance
                .chunk_tasks_per_tick as usize,
        );
        let mut chunks = Vec::with_capacity(chunk_size);
        chunks.extend(self.chunk_queue.drain(0..chunk_size));

        match &mut self.batches_sent_since_ack {
            BatchState::Count(count) => {
                count.add_assign(1);
            }
            state @ BatchState::Initial => *state = BatchState::Waiting,
            BatchState::Waiting => unreachable!(),
        }

        chunks.into_boxed_slice()
    }

    #[must_use]
    pub fn is_chunk_pending(&self, pos: &Vector2<i32>) -> bool {
        // This is probably comparable to hashmap speed due to the relatively small count of chunks
        // (guestimated to be ~ 1024)
        self.chunk_queue.iter().any(|(elem_pos, _)| elem_pos == pos)
    }
}

/// Represents a Minecraft player entity.
///
/// A `Player` is a special type of entity that represents a human player connected to the server.
pub struct Player {
    /// The underlying living entity object that represents the player.
    pub living_entity: LivingEntity,
    /// The player's game profile information, including their username and UUID.
    pub gameprofile: GameProfile,
    /// The client connection associated with the player.
    pub client: Client,
    /// The player's inventory.
    pub inventory: Mutex<PlayerInventory>,
    /// The player's configuration settings. Changes when the player changes their settings.
    pub config: Mutex<PlayerConfig>,
    /// The player's current gamemode (e.g., Survival, Creative, Adventure).
    pub gamemode: AtomicCell<GameMode>,
    /// Manages the player's hunger level.
    pub absorption: AtomicCell<f32>,
    pub enchant_seed: AtomicI32,
    pub hook: Mutex<Option<super::fishing::Hook>>,
    pub draw: Mutex<Option<super::shots::Draw>>,
    pub eating: Mutex<Option<super::use_item::Eating>>,
    pub hunger_manager: HungerManager,
    /// The ID of the currently open container (if any).
    pub ender_chest: Arc<Mutex<Box<dyn pumpkin_inventory::Container>>>,
    pub open_container: AtomicCell<Option<u64>>,
    /// The item currently being held by the player.
    pub carried_item: Mutex<Option<ItemStack>>,
    pub(crate) recovered_inputs: Mutex<Vec<ItemStack>>,
    /// The player's abilities and special powers.
    ///
    /// This field represents the various abilities that the player possesses, such as flight, invulnerability, and other special effects.
    ///
    /// **Note:** When the `abilities` field is updated, the server should send a `send_abilities_update` packet to the client to notify them of the changes.
    pub abilities: Mutex<Abilities>,
    /// The current stage of block destruction of the block the player is breaking.
    pub current_block_destroy_stage: AtomicI32,
    /// Indicates if the player is currently mining a block.
    pub mining: AtomicBool,
    pub start_mining_time: AtomicI32,
    pub riding: AtomicI32,
    pub(crate) camera: AtomicCell<Option<(uuid::Uuid, i32)>>,
    pub(crate) combat_time: Mutex<Option<(i32, i32)>>,
    pub chat: Mutex<crate::net::chat::PlayerChatState>,
    pub latency: AtomicI32,
    pub display_name: Mutex<Option<TextComponent>>,
    pub list_order: AtomicI32,
    pub show_hat: AtomicBool,
    pub pending_play_ping: Mutex<Option<(i32, Instant)>>,
    pub play_ping_ms: AtomicI32,
    pub debug_sample_subscribed: AtomicBool,
    pub progression: Mutex<crate::net::progression::PlayerProgression>,
    pub(crate) map_revisions: std::sync::Mutex<std::collections::HashMap<usize, u64>>,
    pub bundle_selection: std::sync::Mutex<Option<(Option<u64>, usize, usize)>>,
    pub controls: AtomicI32,
    pub menus: crate::net::menus::MenuState,
    pub recipe_settings: Mutex<[(bool, bool); 4]>,
    pub(crate) anchor_spawn: AtomicBool,
    pub(crate) rest_ticks: AtomicU32,
    pub(crate) warning: AtomicCell<(u8, i64)>,
    pub(crate) on_shrieker: AtomicBool,
    pub(crate) movement_base: AtomicCell<Option<(i32, Vector3<f64>)>>,
    pub tick_counter: AtomicI32,
    pub packet_sequence: AtomicI32,
    /// A yaw denotes a forced command spawn. Beds must be revalidated on respawn.
    pub respawn: AtomicCell<Option<(BlockPos, Option<f32>)>>,
    pub sleeping: AtomicCell<Option<BlockPos>>,
    pub sleep_time: AtomicU32,
    pub mining_pos: Mutex<BlockPos>,
    /// A counter for teleport IDs used to track pending teleports.
    pub teleport_id_count: AtomicI32,
    /// The pending teleport information, including the teleport ID and target location.
    pub awaiting_teleport: Mutex<Option<(VarInt, Vector3<f64>)>>,
    /// The coordinates of the chunk section the player is currently watching.
    pub watched_section: AtomicCell<Cylindrical>,
    /// Whether we are waiting for a response after sending a keep alive packet.
    pub wait_for_keep_alive: AtomicBool,
    /// The keep alive packet payload we send. The client should respond with the same id.
    pub keep_alive_id: AtomicI64,
    /// The last time we sent a keep alive packet.
    pub last_keep_alive_time: AtomicCell<Instant>,
    /// The amount of ticks since the player's last attack.
    pub last_attacked_ticks: AtomicU32,
    /// The player's last known experience level.
    pub last_sent_xp: AtomicI32,
    pub last_sent_health: AtomicI32,
    pub last_sent_food: AtomicU32,
    pub last_food_saturation: AtomicBool,
    /// The player's permission level.
    pub permission_lvl: AtomicCell<PermissionLvl>,
    /// Whether the client has reported that it has loaded.
    pub client_loaded: AtomicBool,
    /// The amount of time (in ticks) the client has to report having finished loading before being timed out.
    pub client_loaded_timeout: AtomicU32,
    /// The player's experience level.
    pub experience_level: AtomicI32,
    /// The player's experience progress (`0.0` to `1.0`)
    pub experience_progress: AtomicCell<f32>,
    /// The player's total experience points.
    pub experience_points: AtomicI32,
    pub experience_pick_up_delay: AtomicU32,
    pub chunk_manager: Mutex<ChunkManager>,
    pub has_played_before: AtomicBool,
    pub(crate) saved_realm: i32,
    pub(crate) portal_ticks: AtomicI32,
    pub(crate) last_portal: AtomicCell<Option<BlockPos>>,
    pub survival: super::survival::SurvivalState,
}

impl Player {
    pub async fn new(client: Client, world: Arc<World>, gamemode: GameMode) -> Self {
        let gameprofile = client.gameprofile.lock().await.clone().map_or_else(
            || {
                log::error!("Client {} has no game profile!", client.id);
                GameProfile {
                    id: uuid::Uuid::new_v4(),
                    name: String::new(),
                    properties: vec![],
                    profile_actions: None,
                }
            },
            |profile| profile,
        );
        let player_uuid = gameprofile.id;

        let gameprofile_clone = gameprofile.clone();
        let config = client.config.lock().await.clone().unwrap_or_default();

        Self {
            living_entity: LivingEntity::new(Entity::new(
                player_uuid,
                world,
                Vector3::new(0.0, 0.0, 0.0),
                EntityType::PLAYER,
                matches!(gamemode, GameMode::Creative | GameMode::Spectator),
            )),
            config: Mutex::new(config),
            gameprofile,
            client,
            awaiting_teleport: Mutex::new(None),
            // TODO: Load this from previous instance
            absorption: AtomicCell::new(0.),
            enchant_seed: AtomicI32::new(rand::random()),
            hook: Mutex::new(None),
            draw: Mutex::new(None),
            eating: Mutex::new(None),
            hunger_manager: HungerManager::default(),
            survival: super::survival::SurvivalState::default(),
            current_block_destroy_stage: AtomicI32::new(-1),
            ender_chest: Arc::new(Mutex::new(Box::new(pumpkin_inventory::Chest::default()))),
            open_container: AtomicCell::new(None),
            riding: AtomicI32::new(-1),
            camera: AtomicCell::new(None),
            combat_time: Default::default(),
            chat: Default::default(),
            latency: AtomicI32::new(0),
            display_name: Mutex::new(None),
            list_order: AtomicI32::new(0),
            show_hat: AtomicBool::new(true),
            pending_play_ping: Mutex::new(None),
            play_ping_ms: AtomicI32::new(0),
            debug_sample_subscribed: AtomicBool::new(false),
            progression: Default::default(),
            map_revisions: Default::default(),
            bundle_selection: Default::default(),
            controls: AtomicI32::new(0),
            menus: Default::default(),
            recipe_settings: Default::default(),
            anchor_spawn: AtomicBool::new(false),
            rest_ticks: AtomicU32::new(0),
            warning: AtomicCell::new((0, -200)),
            on_shrieker: AtomicBool::new(false),
            movement_base: AtomicCell::new(None),
            tick_counter: AtomicI32::new(0),
            packet_sequence: AtomicI32::new(-1),
            start_mining_time: AtomicI32::new(0),
            carried_item: Mutex::new(None),
            recovered_inputs: Mutex::new(Vec::new()),
            experience_pick_up_delay: AtomicU32::new(0),
            teleport_id_count: AtomicI32::new(0),
            mining: AtomicBool::new(false),
            respawn: AtomicCell::new(None),
            sleeping: AtomicCell::new(None),
            sleep_time: AtomicU32::new(0),
            mining_pos: Mutex::new(BlockPos(Vector3::new(0, 0, 0))),
            abilities: Mutex::new(Abilities::default()),
            gamemode: AtomicCell::new(gamemode),
            // We want this to be an impossible watched section so that `player_chunker::update_position`
            // will mark chunks as watched for a new join rather than a respawn.
            // (We left shift by one so we can search around that chunk)
            watched_section: AtomicCell::new(Cylindrical::new(
                Vector2::new(i32::MAX >> 1, i32::MAX >> 1),
                unsafe { NonZeroU8::new_unchecked(1) },
            )),
            wait_for_keep_alive: AtomicBool::new(false),
            keep_alive_id: AtomicI64::new(0),
            last_keep_alive_time: AtomicCell::new(std::time::Instant::now()),
            last_attacked_ticks: AtomicU32::new(0),
            client_loaded: AtomicBool::new(false),
            client_loaded_timeout: AtomicU32::new(60),
            // Minecraft has no way to change the default permission level of new players.
            // Minecraft's default permission level is 0.
            permission_lvl: OPERATOR_CONFIG
                .read()
                .await
                .ops
                .iter()
                .find(|op| op.uuid == gameprofile_clone.id)
                .map_or(
                    AtomicCell::new(advanced_config().commands.default_op_level),
                    |op| AtomicCell::new(op.level),
                ),
            inventory: Mutex::new(PlayerInventory::new()),
            experience_level: AtomicI32::new(0),
            experience_progress: AtomicCell::new(0.0),
            experience_points: AtomicI32::new(0),
            // Default to sending 16 chunks per tick.
            chunk_manager: Mutex::new(ChunkManager::new(16)),
            last_sent_xp: AtomicI32::new(-1),
            last_sent_health: AtomicI32::new(-1),
            last_sent_food: AtomicU32::new(0),
            last_food_saturation: AtomicBool::new(true),
            has_played_before: AtomicBool::new(false),
            saved_realm: 0,
            portal_ticks: AtomicI32::new(0),
            last_portal: AtomicCell::new(None),
        }
    }

    /// Spawns a task associated with this player-client. All tasks spawned with this method are awaited
    /// when the client. This means tasks should complete in a reasonable amount of time or select
    /// on `Self::await_close_interrupt` to cancel the task when the client is closed
    ///
    /// Returns an `Option<JoinHandle<F::Output>>`. If the client is closed, this returns `None`.
    pub fn spawn_task<F>(&self, task: F) -> Option<JoinHandle<F::Output>>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.client.spawn_task(task)
    }

    pub fn inventory(&self) -> &Mutex<PlayerInventory> {
        &self.inventory
    }

    /// Removes the [`Player`] out of the current [`World`].
    #[allow(unused_variables)]
    pub async fn remove(self: &Arc<Self>) {
        self.dismount().await;
        if let Some(hook) = self.hook.lock().await.take() {
            hook.entity.remove().await;
        }
        let world = self.world().await;
        world.remove_player(self, true).await;

        let cylindrical = self.watched_section.load();

        // Radial chunks are all of the chunks the player is theoretically viewing.
        // Given enough time, all of these chunks will be in memory.
        let radial_chunks = cylindrical.all_chunks_within();

        log::debug!(
            "Removing player {} ({}), unwatching {} chunks",
            self.gameprofile.name,
            self.client.id,
            radial_chunks.len()
        );

        let level = &world.level;

        // Decrement the value of watched chunks
        let chunks_to_clean = level.mark_chunks_as_not_watched(&radial_chunks).await;
        // Remove chunks with no watchers from the cache
        level.clean_chunks(&chunks_to_clean).await;
        world.invalidate_chunk_caches(&chunks_to_clean);
        // Remove left over entries from all possiblily loaded chunks
        level.clean_memory();

        log::debug!(
            "Removed player id {} ({}) from world {} ({} chunks remain cached)",
            self.gameprofile.name,
            self.client.id,
            "world", // TODO: Add world names
            level.loaded_chunk_count(),
        );

        level.clean_up_log().await;

        //self.world().level.list_cached();
    }

    pub async fn attack(&self, victim: Arc<dyn EntityBase>) {
        let world = self.world().await;
        let victim_entity = victim.get_entity();
        let attacker_entity = &self.living_entity.entity;
        if victim_entity.entity_id == attacker_entity.entity_id
            || self.gamemode.load() == GameMode::Spectator
            || self.living_entity.health.load() <= 0.0
        {
            return;
        }
        let config = &advanced_config().pvp;

        let inventory = self.inventory().lock().await;
        let item_slot = inventory.held_item();

        let base_damage = 1.0;
        let base_attack_speed = 4.0;

        let mut damage_multiplier = 1.0;
        let mut add_damage = 0.0;
        let mut add_speed = 0.0;

        let main_slot = inventory.get_selected_slot();
        let weapon = item_slot.cloned();
        let weapon_wear: u32 = item_slot.map_or(0, |s| {
            let k = s.item.registry_key;
            if k.ends_with("_sword") || matches!(k, "mace" | "trident") {
                1
            } else if k.ends_with("_axe")
                || k.ends_with("_pickaxe")
                || k.ends_with("_shovel")
                || k.ends_with("_hoe")
            {
                2
            } else {
                0
            }
        });
        let holding_axe = item_slot.is_some_and(|s| s.item.registry_key.ends_with("_axe"));
        let holding_mace =
            item_slot.is_some_and(|s| s.item.id == pumpkin_data::item::Item::MACE.id);
        let mace_density = item_slot.map_or(0, |s| super::enchanting::level(s, "density"));
        let mace_breach = item_slot.map_or(0, |s| super::enchanting::level(s, "breach"));
        let mace_wind_burst = item_slot.map_or(0, |s| super::enchanting::level(s, "wind_burst"));
        let enchant = |name| {
            weapon
                .as_ref()
                .map_or(0, |s| super::enchanting::level(s, name))
        };
        let target = victim_entity.entity_type.resource_name;
        let bane = if super::enchanting::sensitive(target, "bane_of_arthropods") {
            enchant("bane_of_arthropods")
        } else {
            0
        };
        let mut extra = 2.5 * f64::from(bane);
        for name in ["impaling", "smite"] {
            if super::enchanting::sensitive(target, name) {
                extra += 2.5 * f64::from(enchant(name));
            }
        }
        // Get the attack damage
        if let Some(item_stack) = item_slot {
            let sharp = super::enchanting::level(item_stack, "sharpness");
            if sharp > 0 {
                extra += 0.5 + 0.5 * f64::from(sharp);
            }
            // TODO: this should be cached in memory
            if let Some(modifiers) = &item_stack.item.components.attribute_modifiers {
                for item_mod in modifiers.modifiers {
                    if item_mod.operation == Operation::AddValue {
                        if item_mod.id == "minecraft:base_attack_damage" {
                            add_damage += item_mod.amount;
                        }
                        if item_mod.id == "minecraft:base_attack_speed" {
                            add_speed = item_mod.amount;
                        }
                    }
                }
            }
        }
        drop(inventory);

        if let Some(effect) = self.living_entity.get_effect(EffectType::Strength).await {
            add_damage += 3.0 * (1.0 + f64::from(effect.amplifier));
        }
        if let Some(effect) = self.living_entity.get_effect(EffectType::Weakness).await {
            add_damage -= 4.0 * (1.0 + f64::from(effect.amplifier));
        }
        let attack_speed = base_attack_speed + add_speed;

        let attack_cooldown_progress = self.get_attack_cooldown_progress(0.5, attack_speed);
        self.last_attacked_ticks
            .store(0, std::sync::atomic::Ordering::Relaxed);

        // Only reduce attack damage if in cooldown
        // Enchantment damage scales linearly with charge.
        if attack_cooldown_progress < 1.0 {
            damage_multiplier = 0.2 + attack_cooldown_progress.powi(2) * 0.8;
        }
        // Modify the added damage based on the multiplier.
        let mut damage = (base_damage + add_damage) * damage_multiplier;

        let pos = victim_entity.pos.load();

        let mut attack_type = AttackType::new(self, attack_cooldown_progress as f32).await;
        if matches!(attack_type, AttackType::Sweeping)
            && !advanced_config().combat.sweep_attack_enabled
        {
            attack_type = AttackType::Strong;
        }

        if matches!(attack_type, AttackType::Critical) {
            damage *= f64::from(advanced_config().combat.critical_hit_multiplier);
        }

        damage += extra * attack_cooldown_progress;
        // Vanilla 1.21.4 Mace smash attack when falling > 1.5 blocks.
        let mut mace_smash = false;
        let mut mace_fall = 0.0f32;
        if holding_mace
            && !attacker_entity.on_ground.load(Ordering::Relaxed)
            && !attacker_entity.fall_flying.load(Ordering::Relaxed)
            && self.riding.load(Ordering::Relaxed) < 0
        {
            let fall = self.living_entity.fall_distance.load();
            if fall > 1.5 {
                mace_smash = true;
                mace_fall = fall;
                let bonus = if fall <= 3.0 {
                    4.0 * fall
                } else if fall <= 8.0 {
                    12.0 + 2.0 * (fall - 3.0)
                } else {
                    22.0 + (fall - 8.0)
                } + f32::from(mace_density) * 0.5 * fall;
                damage += f64::from(bonus);
            }
        }

        // Vanilla axe shield break: disables a blocking player's shield for 5 seconds (100 ticks).
        let pvp_enabled = config.enabled
            && world
                .gamerules
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .pvp;
        if holding_axe
            && advanced_config().survival.shield_blocking_enabled
            && let Some(victim_player) = world.get_player_by_id(victim_entity.entity_id).await
            && pvp_enabled
            && matches!(
                victim_player.gamemode.load(),
                GameMode::Survival | GameMode::Adventure
            )
            && victim_player.shield_faces(self.position())
            && victim_player.has_active_shield().await
            && victim_player
                .survival
                .shield_cooldown_ticks
                .load(Ordering::Relaxed)
                == 0
        {
            victim_player.damage_held_shield(damage as f32).await;
            let disable_ticks = advanced_config().combat.shield_disable_ticks;
            if disable_ticks > 0 {
                victim_player.disable_shield(disable_ticks).await;
            }
            if weapon_wear > 0 {
                self.damage_matching_slot(main_slot, weapon_wear, false, weapon.as_ref())
                    .await;
            }
            if matches!(attack_type, AttackType::Knockback) {
                attacker_entity.set_sprinting(false).await;
            }
            return;
        }

        let armor_breach = if holding_mace { mace_breach } else { 0 };
        let hit = if let Some(player) = world.get_player_by_id(victim_entity.entity_id).await {
            player
                .take_hit_with_breach(
                    damage as f32,
                    DamageType::PLAYER_ATTACK,
                    false,
                    armor_breach,
                    Some(self.position()),
                    0,
                )
                .await
        } else if armor_breach > 0
            && let Some(mob) = victim.mob()
        {
            mob.damage_with_breach(damage as f32, DamageType::PLAYER_ATTACK, armor_breach)
                .await
        } else {
            victim
                .damage(damage as f32, DamageType::PLAYER_ATTACK)
                .await
        };
        if !hit {
            world
                .play_sound(
                    Sound::EntityPlayerAttackNodamage,
                    SoundCategory::Players,
                    &self.living_entity.entity.pos.load(),
                )
                .await;
            return;
        }

        if let Some(living) = victim.get_living_entity() {
            living.last_player_hit.store(Some(self.entity_id()));
            living.villager_hurt_by(self.gameprofile.id).await;
            living.looting.store(enchant("looting"), Ordering::Relaxed);
            if bane > 0 {
                let duration = 20 + i32::from(rand::random::<u16>() % (10 * u16::from(bane) + 1));
                living
                    .add_effect(super::effect::Effect {
                        r#type: EffectType::Slowness,
                        duration,
                        amplifier: 3,
                        ambient: false,
                        show_particles: true,
                        show_icon: true,
                    })
                    .await;
            }
            let ticks = u16::from(enchant("fire_aspect")) * 80;
            if let Some(player) = world.get_player_by_id(victim_entity.entity_id).await {
                player
                    .survival
                    .fire_ticks
                    .fetch_max(ticks as i16, Ordering::Relaxed);
                player.thorns(self).await;
            } else if ticks > 0 {
                living.ignite_mob(ticks).await;
            }

            if weapon_wear > 0 {
                self.damage_matching_slot(main_slot, weapon_wear, false, weapon.as_ref())
                    .await;
            }
            self.enter_combat().await;
            let mut knockback_strength = 1.0 + f64::from(enchant("knockback"));
            player_attack_sound(&pos, &world, attack_type).await;
            match attack_type {
                AttackType::Knockback => {
                    knockback_strength += 1.0;
                    attacker_entity.set_sprinting(false).await;
                }
                AttackType::Sweeping => {
                    combat::spawn_sweep_particle(attacker_entity, &world, &pos).await;
                    let level = f64::from(enchant("sweeping_edge"));
                    let aoe =
                        (1. + (base_damage + add_damage).max(0.) * level / (level + 1.)) as f32;
                    let mut nearby: Vec<Arc<dyn EntityBase>> = world
                        .entities
                        .read()
                        .await
                        .values()
                        .filter(|t| {
                            t.get_living_entity().is_some_and(|l| l.health.load() > 0.)
                                && t.get_entity().pos.load().squared_distance_to_vec(pos) < 4.
                        })
                        .cloned()
                        .collect();
                    if pvp_enabled {
                        for player in world.nearby_player_list(pos, 2.).await {
                            if player.living_entity.health.load() > 0.
                                && matches!(
                                    player.gamemode.load(),
                                    GameMode::Survival | GameMode::Adventure
                                )
                            {
                                nearby.push(player);
                            }
                        }
                    }
                    for other in nearby {
                        let ent = other.get_entity();
                        if ent.entity_id == attacker_entity.entity_id
                            || ent.entity_id == victim_entity.entity_id
                            || ent.pos.load().squared_distance_to_vec(self.position()) >= 9.
                            || (ent.pos.load().y - pos.y).abs() > 1.0
                        {
                            continue;
                        }
                        let hit = if let Some(player) = world.get_player_by_id(ent.entity_id).await
                        {
                            player
                                .take_hit(
                                    aoe,
                                    DamageType::PLAYER_ATTACK,
                                    false,
                                    Some(self.position()),
                                )
                                .await
                        } else {
                            other.damage(aoe, DamageType::PLAYER_ATTACK).await
                        };
                        if hit {
                            if let Some(l) = other.get_living_entity() {
                                l.last_player_hit.store(Some(self.entity_id()));
                                l.villager_hurt_by(self.gameprofile.id).await;
                                l.looting.store(enchant("looting"), Ordering::Relaxed);
                            }
                            if let Some(player) = world.get_player_by_id(ent.entity_id).await {
                                player.thorns(self).await;
                            }
                            if config.knockback {
                                combat::handle_knockback(attacker_entity, &world, ent, 0.8).await;
                            }
                        }
                    }
                }
                _ => {}
            };
            if config.knockback {
                combat::handle_knockback(
                    attacker_entity,
                    &world,
                    victim_entity,
                    knockback_strength,
                )
                .await;
            }
            if mace_smash {
                if damage >= 100.0 {
                    self.grant_action("minecraft:adventure/overoverkill").await;
                }
                self.living_entity.fall_distance.store(0.0);
                let smash_sound = if mace_fall > 5.0 {
                    Sound::ItemMaceSmashGroundHeavy
                } else {
                    Sound::ItemMaceSmashGround
                };
                world
                    .play_sound(smash_sound, SoundCategory::Players, &pos)
                    .await;
                // AoE smash knockback to nearby entities within 3.5 blocks.
                let mut nearby: Vec<Arc<dyn EntityBase>> = world
                    .entities
                    .read()
                    .await
                    .values()
                    .filter(|e| {
                        let ent = e.get_entity();
                        ent.entity_id != attacker_entity.entity_id
                            && ent.entity_id != victim_entity.entity_id
                            && e.get_living_entity().is_some_and(|l| l.health.load() > 0.)
                            && ent.pos.load().squared_distance_to_vec(pos) <= 12.25
                    })
                    .cloned()
                    .collect();
                if pvp_enabled {
                    for p in world.nearby_player_list(pos, 3.5).await {
                        if p.entity_id() != attacker_entity.entity_id
                            && p.entity_id() != victim_entity.entity_id
                            && p.living_entity.health.load() > 0.
                            && matches!(p.gamemode.load(), GameMode::Survival | GameMode::Adventure)
                        {
                            nearby.push(p);
                        }
                    }
                }
                for other in nearby {
                    let oe = other.get_entity();
                    let delta = oe.pos.load().sub(&pos);
                    let dist = delta.length().max(0.1);
                    let push = Vector3::new(delta.x / dist * 0.65, 0.45, delta.z / dist * 0.65);
                    oe.set_velocity(push).await;
                }
                if mace_wind_burst > 0 {
                    let boost = Vector3::new(0.0, 0.7 + 0.35 * f64::from(mace_wind_burst), 0.0);
                    attacker_entity.set_velocity(boost).await;
                }
            }
        }

        if config.swing {}
    }

    pub async fn show_title(&self, text: &TextComponent, mode: &TitleMode) {
        match mode {
            TitleMode::Title => self.client.enqueue_packet(&CTitleText::new(text)).await,
            TitleMode::SubTitle => self.client.enqueue_packet(&CSubtitle::new(text)).await,
            TitleMode::ActionBar => self.client.enqueue_packet(&CActionBar::new(text)).await,
        }
    }

    pub async fn spawn_particle(
        &self,
        position: Vector3<f64>,
        offset: Vector3<f32>,
        max_speed: f32,
        particle_count: i32,
        pariticle: Particle,
    ) {
        self.client
            .enqueue_packet(&CParticle::new(
                false,
                false,
                position,
                offset,
                max_speed,
                particle_count,
                VarInt(pariticle as i32),
                &[],
            ))
            .await;
    }

    pub async fn play_sound(
        &self,
        sound_id: u16,
        category: SoundCategory,
        position: &Vector3<f64>,
        volume: f32,
        pitch: f32,
        seed: f64,
    ) {
        self.client
            .enqueue_packet(&CSoundEffect::new(
                IdOr::Id(u32::from(sound_id)),
                category,
                position,
                volume,
                pitch,
                seed,
            ))
            .await;
    }

    /// Stops a sound playing on the client.
    ///
    /// # Arguments
    ///
    /// * `sound_id`: An optional `Identifier` specifying the sound to stop. If `None`, all sounds in the specified category (if any) will be stopped.
    /// * `category`: An optional `SoundCategory` specifying the sound category to stop. If `None`, all sounds with the specified identifier (if any) will be stopped.
    pub async fn stop_sound(&self, sound_id: Option<Identifier>, category: Option<SoundCategory>) {
        self.client
            .enqueue_packet(&CStopSound::new(sound_id, category))
            .await;
    }

    pub async fn tick(&self, server: &Server) {
        if self.client.resyncing() {
            if self.client.configuration_expired() {
                self.client.close();
            }
            return;
        }
        if self
            .client
            .closed
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            return;
        }
        if self.packet_sequence.load(Ordering::Relaxed) > -1 {
            self.client
                .enqueue_packet(&CAcknowledgeBlockChange::new(
                    self.packet_sequence.swap(-1, Ordering::Relaxed).into(),
                ))
                .await;
        }
        let xp = self.experience_pick_up_delay.load(Ordering::Relaxed);
        if xp > 0 {
            let _ = self.experience_pick_up_delay.compare_exchange(
                xp,
                xp - 1,
                Ordering::Relaxed,
                Ordering::Relaxed,
            );
        }

        let chunk_of_chunks = {
            let mut chunk_manager = self.chunk_manager.lock().await;
            chunk_manager
                .can_send_chunk()
                .then(|| chunk_manager.next_chunk())
        };

        if let Some(chunk_of_chunks) = chunk_of_chunks {
            let chunk_count = chunk_of_chunks.len();
            let world = self.world().await;
            self.client.enqueue_packet(&CChunkBatchStart).await;
            for (pos, chunk) in chunk_of_chunks {
                if let Some(packet_bytes) = world.get_or_build_chunk_packet(pos, &chunk).await {
                    self.client.enqueue_packet_data(packet_bytes).await;
                }
                self.send_signs(pos.x, pos.z).await;
                self.send_spawners(pos.x, pos.z).await;
            }
            self.client
                .enqueue_packet(&CChunkBatchEnd::new(chunk_count))
                .await;
        }

        if self.sleeping.load().is_some() {
            self.rest_ticks.store(0, Ordering::Relaxed);
        } else {
            let _ = self
                .rest_ticks
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                    Some(n.saturating_add(1))
                });
        }
        let tick = self.tick_counter.fetch_add(1, Ordering::Relaxed) + 1;
        if tick % 20 == 0 && self.has_client_loaded() {
            self.inventory_advancements().await;
        }
        if tick % 20 == 0 {
            // Do not retry a ground drop or change another open menu's state ID.
            if self.open_container.load().is_none()
                && let Ok(mut pending) = self.recovered_inputs.try_lock()
                && !pending.is_empty()
                && let Ok(mut inventory) = self.inventory.try_lock()
                && let Some(stack) = pending.last_mut()
                && let Some(slot) = inventory.insert_returned(stack)
            {
                if stack.item_count == 0 {
                    pending.pop();
                }
                drop(pending);
                self.sync_inventory_slot(&mut inventory, slot).await;
            }
            self.increment_stat(
                crate::net::progression::STAT_CUSTOM,
                crate::net::progression::CUSTOM_STAT_PLAY_TIME,
                20,
            )
            .await;
        }
        self.finish_combat(false).await;

        if self.mining.load(Ordering::Relaxed) {
            let pos = *self.mining_pos.lock().await;
            let world = self.world().await;
            if let Ok((block, state)) = world.get_block_and_block_state(&pos).await {
                // Is the block broken?
                if state.air {
                    world
                        .set_block_breaking(&self.living_entity.entity, pos, -1)
                        .await;
                    self.current_block_destroy_stage
                        .store(-1, Ordering::Relaxed);
                    self.mining.store(false, Ordering::Relaxed);
                } else {
                    self.continue_mining(
                        pos,
                        &world,
                        &state,
                        block.name,
                        self.start_mining_time.load(Ordering::Relaxed),
                    )
                    .await;
                }
            } else {
                self.current_block_destroy_stage
                    .store(-1, Ordering::Relaxed);
                self.mining.store(false, Ordering::Relaxed);
            }
        }

        self.last_attacked_ticks
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);

        self.living_entity.tick(server).await;
        self.tick_map().await;
        self.tick_fishing().await;
        self.tick_use().await;
        self.tick_survival().await;
        self.tick_potions().await;
        self.hunger_manager.tick(self).await;

        // experience handling
        self.tick_experience().await;
        self.tick_health().await;

        // Timeout/keep alive handling
        self.tick_client_load_timeout();

        let now = Instant::now();
        if now.duration_since(self.last_keep_alive_time.load()) >= Duration::from_secs(15) {
            self.client.expire_session_requests().await;
            // We never got a response from the last keep alive we sent.
            if self
                .wait_for_keep_alive
                .load(std::sync::atomic::Ordering::Relaxed)
            {
                self.kick(TextComponent::translate("disconnect.timeout", []))
                    .await;
                return;
            }
            self.wait_for_keep_alive
                .store(true, std::sync::atomic::Ordering::Relaxed);
            self.last_keep_alive_time.store(now);
            let id = now.elapsed().as_millis() as i64;
            self.keep_alive_id
                .store(id, std::sync::atomic::Ordering::Relaxed);
            self.client.enqueue_packet(&CKeepAlive::new(id)).await;
        }
    }

    async fn continue_mining(
        &self,
        location: BlockPos,
        world: &World,
        state: &BlockState,
        block_name: &str,
        starting_time: i32,
    ) {
        let time = self.tick_counter.load(Ordering::Relaxed) - starting_time;
        let speed = block::calc_block_breaking(self, state, block_name).await * (time + 1) as f32;
        let progress = (speed * 10.0) as i32;
        if progress != self.current_block_destroy_stage.load(Ordering::Relaxed) {
            world
                .set_block_breaking(&self.living_entity.entity, location, progress)
                .await;
            self.current_block_destroy_stage
                .store(progress, Ordering::Relaxed);
        }
    }

    pub async fn jump(&self) {
        if self.living_entity.entity.sprinting.load(Ordering::Relaxed) {
            self.add_exhaustion(0.2).await;
        } else {
            self.add_exhaustion(0.05).await;
        }
    }

    #[expect(clippy::cast_precision_loss)]
    pub async fn progress_motion(&self, delta_pos: Vector3<f64>) {
        // TODO: Swimming, gliding...
        if self.living_entity.entity.on_ground.load(Ordering::Relaxed) {
            let delta = (delta_pos.horizontal_length() * 100.0).round() as i32;
            if delta > 0 {
                if self.living_entity.entity.sprinting.load(Ordering::Relaxed) {
                    self.add_exhaustion(0.1 * delta as f32 * 0.01).await;
                } else {
                    self.add_exhaustion(0.0 * delta as f32 * 0.01).await;
                }
            }
        }
    }

    pub fn has_client_loaded(&self) -> bool {
        self.client_loaded.load(Ordering::Relaxed)
            || self.client_loaded_timeout.load(Ordering::Relaxed) == 0
    }

    pub fn set_client_loaded(&self, loaded: bool) {
        if !loaded {
            self.client_loaded_timeout.store(60, Ordering::Relaxed);
        }
        self.client_loaded.store(loaded, Ordering::Relaxed);
    }

    pub fn get_attack_cooldown_progress(&self, base_time: f64, attack_speed: f64) -> f64 {
        let x = f64::from(
            self.last_attacked_ticks
                .load(std::sync::atomic::Ordering::Acquire),
        ) + base_time;

        let progress_per_tick = f64::from(BASIC_CONFIG.tps) / attack_speed;
        let progress = x / progress_per_tick;
        progress.clamp(0.0, 1.0)
    }

    pub const fn entity_id(&self) -> EntityId {
        self.living_entity.entity.entity_id
    }

    pub async fn world(&self) -> Arc<World> {
        self.living_entity.entity.world.read().await.clone()
    }

    pub fn position(&self) -> Vector3<f64> {
        self.living_entity.entity.pos.load()
    }

    /// Updates the current abilities the player has.
    pub async fn send_abilities_update(&self) {
        let mut b = 0i8;
        let abilities = &self.abilities.lock().await;

        if abilities.invulnerable {
            b |= 1;
        }
        if abilities.flying {
            b |= 2;
        }
        if abilities.allow_flying {
            b |= 4;
        }
        if abilities.creative {
            b |= 8;
        }
        self.client
            .enqueue_packet(&CPlayerAbilities::new(
                b,
                abilities.fly_speed,
                abilities.walk_speed,
            ))
            .await;
    }

    /// Updates the client of the player's current permission level.
    pub async fn send_permission_lvl_update(&self) {
        let status = match self.permission_lvl.load() {
            PermissionLvl::Zero => EntityStatus::SetOpLevel0,
            PermissionLvl::One => EntityStatus::SetOpLevel1,
            PermissionLvl::Two => EntityStatus::SetOpLevel2,
            PermissionLvl::Three => EntityStatus::SetOpLevel3,
            PermissionLvl::Four => EntityStatus::SetOpLevel4,
        };
        self.world()
            .await
            .send_entity_status(&self.living_entity.entity, status)
            .await;
    }

    /// Sets the player's permission level and notifies the client.
    pub async fn set_permission_lvl(
        self: &Arc<Self>,
        lvl: PermissionLvl,
        command_dispatcher: &CommandDispatcher,
    ) {
        self.permission_lvl.store(lvl);
        self.send_permission_lvl_update().await;
        client_suggestions::send_c_commands_packet(self, command_dispatcher).await;
    }

    /// Sends the world time to only this player.
    pub async fn send_time(&self, world: &World) {
        let (world_age, time_of_day) = {
            let l_world = world.level_time.lock().await;
            (l_world.world_age, l_world.time_of_day)
        };
        self.client
            .enqueue_packet(&CUpdateTime::new(world_age, time_of_day, true))
            .await;
    }

    /// Sends a world's mobs to only this player.
    pub async fn send_mobs(self: &Arc<Self>, world: &World) {
        let visibility = super::tracker::JoinVisibility::new(self);
        let entities: Vec<_> = {
            let entities = world.entities.read().await;
            entities
                .values()
                .filter(|entity| visibility.visible(entity.get_entity()))
                .cloned()
                .collect()
        };
        for entity in entities {
            super::tracker::watch(entity.as_ref(), self, true).await;
        }
    }

    pub(crate) async fn reset_watched_chunks(&self, world: &World) {
        let radial_chunks = self.watched_section.load().all_chunks_within();
        self.watched_section.store(Cylindrical::new(
            Vector2::new(i32::MAX >> 1, i32::MAX >> 1),
            unsafe { NonZeroU8::new_unchecked(1) },
        ));
        *self.chunk_manager.lock().await = ChunkManager::new(16);
        let level = &world.level;
        let chunks_to_clean = level.mark_chunks_as_not_watched(&radial_chunks).await;
        if !chunks_to_clean.is_empty() {
            level.clean_chunks(&chunks_to_clean).await;
            world.invalidate_chunk_caches(&chunks_to_clean);
        }
    }

    async fn close_open_menu_for_world(&self, world: &Arc<World>) {
        self.bundle_selection
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        self.menus.clear().await;
        let mut temporary_inputs = Vec::new();
        if let Some(id) = self.open_container.swap(None) {
            let (lid, view) = {
                let mut open_containers = world.open_containers.write().await;
                if let Some(container) = open_containers.get_mut(&id) {
                    container.remove_player(self.entity_id());
                }
                let block = open_containers.get(&id).and_then(|c| c.get_block());
                let lid = open_containers
                    .get(&id)
                    .and_then(|view| Some((view.get_location()?, view.get_block()?, view.second)));
                let temporary = block.is_none()
                    || block.is_some_and(|b| {
                        matches!(
                            b.name,
                            "ender_chest"
                                | "enchanting_table"
                                | "crafting_table"
                                | "anvil"
                                | "chipped_anvil"
                                | "damaged_anvil"
                                | "grindstone"
                                | "loom"
                                | "stonecutter"
                                | "lectern"
                                | "beacon"
                                | "smithing_table"
                                | "cartography_table"
                        )
                    });
                let view = if temporary {
                    open_containers.remove(&id)
                } else {
                    None
                };
                (lid, view)
            };
            if let Some((first, b, second)) = lid {
                world.sync_storage_lid(first, &b, second, false).await;
                if b.name == "trapped_chest" {
                    for at in [Some(first), second].into_iter().flatten() {
                        world.update_neighbors(&at, None).await;
                    }
                }
            }
            self.close_container().await;
            if let Some(view) = view {
                temporary_inputs = Self::returnable_inputs(&view).await;
            }
        }
        let cursor = self.carried_item.lock().await.take();
        let craft_inputs = {
            let mut inv = self.inventory.lock().await;
            if let Ok(output) = inv.get_slot(0) {
                *output = None;
            }
            (1..=4)
                .filter_map(|i| inv.get_slot(i).ok()?.take())
                .collect::<Vec<_>>()
        };
        for stack in cursor
            .into_iter()
            .chain(craft_inputs)
            .chain(temporary_inputs)
        {
            if stack.item_count > 0 {
                self.return_stack(stack).await;
            }
        }
    }

    async fn unload_watched_chunks(&self, world: &World) {
        let radial_chunks = self.watched_section.load().all_chunks_within();
        let level = &world.level;
        let chunks_to_clean = level.mark_chunks_as_not_watched(&radial_chunks).await;
        level.clean_chunks(&chunks_to_clean).await;
        world.invalidate_chunk_caches(&chunks_to_clean);
        for chunk in chunks_to_clean {
            self.client
                .enqueue_packet(&CUnloadChunk::new(chunk.x, chunk.z))
                .await;
        }

        self.watched_section.store(Cylindrical::new(
            Vector2::new(i32::MAX >> 1, i32::MAX >> 1),
            unsafe { NonZeroU8::new_unchecked(1) },
        ));
    }

    /// Teleports the player to a different world or dimension with an optional position, yaw, and pitch.
    pub async fn teleport_world(
        self: &Arc<Self>,
        new_world: Arc<World>,
        position: Option<Vector3<f64>>,
        yaw: Option<f32>,
        pitch: Option<f32>,
    ) {
        let current_world = self.living_entity.entity.world.read().await.clone();
        let position = if let Some(pos) = position {
            pos
        } else {
            let Some(spawn) = new_world.safe_world_spawn().await else {
                self.send_system_message(&TextComponent::text(
                    "No safe spawn in the destination world.",
                ))
                .await;
                return;
            };
            spawn
        };
        let yaw = yaw.unwrap_or_else(|| new_world.spawn_yaw());
        let pitch = pitch.unwrap_or(10.0);

        send_cancellable! {{
            PlayerChangeWorldEvent {
                player: self.clone(),
                previous_world: current_world.clone(),
                new_world: new_world.clone(),
                position,
                yaw,
                pitch,
                cancelled: false,
            };

            'after: {
                let position = event.position;
                let yaw = event.yaw;
                let pitch = event.pitch;
                let new_world = event.new_world;

                self.set_client_loaded(false);
                let uuid = self.gameprofile.id;
                self.close_open_menu_for_world(&current_world).await;
                self.reset_camera(false).await;
                self.finish_combat(true).await;
                self.dismount().await;
                self.reset_watched_chunks(&current_world).await;
                {
                    let entities = current_world.entities.read().await;
                    for entity in entities.values() {
                        entity.get_entity().forget_viewer(self.client.id);
                    }
                }
                current_world.remove_player(self, false).await;
                *self.living_entity.entity.world.write().await = new_world.clone();
                new_world.players.write().await.insert(uuid, self.clone());
                let last_pos = self.living_entity.last_pos.load();
                let death_dimension = current_world.dimension_type.name();
                let death_location = BlockPos::floored(last_pos.x, last_pos.y, last_pos.z);
                self.client
                    .send_packet_now(&CRespawn::new(
                        (new_world.dimension_type as u8).into(),
                        new_world.dimension_type.name(),
                        pumpkin_world::biome::hash_seed(new_world.level.seed.0 as i64),
                        self.gamemode.load() as u8,
                        self.gamemode.load() as i8,
                        false,
                        false,
                        Some((death_dimension, death_location)),
                        0.into(),
                        new_world.sea_level.into(),
                        1,
                    ))
                    .await;
                self.send_abilities_update().await;
                self.send_permission_lvl_update().await;
                self.clone().request_teleport(position, yaw, pitch).await;
                self.living_entity.last_pos.store(position);

                new_world.send_world_info(self, position, yaw, pitch).await;
                new_world.send_existing_players(self).await;
                self.send_mobs(&new_world).await;
                self.send_time(&new_world).await;
                new_world.send_weather(self).await;
                self.send_inventory().await;
                self.sync_player_attributes().await;
                self.last_sent_xp.store(-1, Ordering::Relaxed);
                self.tick_experience().await;
            }
        }}
    }

    /// `yaw` and `pitch` are in degrees.
    /// Rarly used, for example when waking up the player from a bed or their first time spawn. Otherwise, the `teleport` method should be used.
    /// The player should respond with the `SConfirmTeleport` packet.
    pub async fn request_teleport(self: &Arc<Self>, position: Vector3<f64>, yaw: f32, pitch: f32) {
        self.living_entity.fall_distance.store(0.0);
        // This is the ultra special magic code used to create the teleport id
        // This returns the old value
        // This operation wraps around on overflow.

        send_cancellable! {{
            PlayerTeleportEvent {
                player: self.clone(),
                from: self.living_entity.entity.pos.load(),
                to: position,
                cancelled: false,
            };

            'after: {
                let position = event.to;
                self.reset_camera(false).await;
                let i = self
                    .teleport_id_count
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let teleport_id = i + 1;
                self.living_entity.set_pos(position);
                let entity = &self.living_entity.entity;
                entity.set_rotation(yaw, pitch);
                *self.awaiting_teleport.lock().await = Some((teleport_id.into(), position));
                self.client
                    .send_packet_now(&CPlayerPosition::new(
                        teleport_id.into(),
                        position,
                        Vector3::new(0.0, 0.0, 0.0),
                        yaw,
                        pitch,
                        // TODO
                        &[],
                    )).await;
            }
        }}
    }

    /// Teleports the player to a different position with an optional yaw and pitch.
    /// This method is identical to `entity.teleport()` but emits a `PlayerTeleportEvent` instead of a `EntityTeleportEvent`.
    pub async fn teleport(self: &Arc<Self>, position: Vector3<f64>, yaw: f32, pitch: f32) {
        send_cancellable! {{
            PlayerTeleportEvent {
                player: self.clone(),
                from: self.living_entity.entity.pos.load(),
                to: position,
                cancelled: false,
            };

            'after: {
                let position = event.to;
                self.living_entity
                    .entity
                    .world
                    .read()
                    .await
                    .broadcast_packet_all(&CTeleportEntity::new(
                        self.living_entity.entity.entity_id.into(),
                        position,
                        Vector3::new(0.0, 0.0, 0.0),
                        yaw,
                        pitch,
                        // TODO
                        &[],
                        self.living_entity
                            .entity
                            .on_ground
                            .load(std::sync::atomic::Ordering::SeqCst),
                    ))
                    .await;
                self.living_entity.entity.set_pos(position);
                self.living_entity.entity.set_rotation(yaw, pitch);
            }
        }}
    }

    pub fn block_interaction_range(&self) -> f64 {
        if self.gamemode.load() == GameMode::Creative {
            5.0
        } else {
            4.5
        }
    }

    pub fn can_interact_with_block_at(&self, pos: &BlockPos, additional_range: f64) -> bool {
        let d = self.block_interaction_range() + additional_range;
        let box_pos = BoundingBox::from_block(pos);
        let entity_pos = self.living_entity.entity.pos.load();
        let standing_eye_height = self.living_entity.entity.standing_eye_height;
        box_pos.squared_magnitude(Vector3 {
            x: entity_pos.x,
            y: entity_pos.y + f64::from(standing_eye_height),
            z: entity_pos.z,
        }) < d * d
    }

    /// Kicks the player with a reason depending on the connection state.
    pub async fn kick(&self, reason: TextComponent) {
        if self
            .client
            .closed
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            log::debug!(
                "Tried to kick client id {} but connection is closed!",
                self.client.id
            );
            return;
        }

        if self.client.play_paused() {
            self.client.kick(reason).await;
            return;
        }
        self.client
            .send_packet_now(&CPlayDisconnect::new(&reason))
            .await;

        log::info!(
            "Kicked player {} (client {}) for {}",
            self.gameprofile.name,
            self.client.id,
            reason.to_pretty_console()
        );

        self.client.close();
    }

    pub(crate) fn max_health(&self) -> f32 {
        self.living_entity.max_health()
    }

    pub fn can_food_heal(&self) -> bool {
        let health = self.living_entity.health.load();
        let max_health = self.max_health();
        health > 0.0 && health < max_health
    }

    pub async fn add_exhaustion(&self, exhaustion: f32) {
        let abilities = self.abilities.lock().await;
        if abilities.invulnerable {
            return;
        }
        self.hunger_manager.add_exhausten(exhaustion);
    }

    pub async fn heal(&self, additional_health: f32) {
        if !self.can_food_heal() || !additional_health.is_finite() || additional_health <= 0.0 {
            return;
        }
        self.living_entity
            .set_health(
                (self.living_entity.health.load() + additional_health).min(self.max_health()),
            )
            .await;
        self.send_health().await;
    }

    pub async fn send_health(&self) {
        self.client
            .enqueue_packet(&CSetHealth::new(
                self.living_entity.health.load(),
                self.hunger_manager.level.load().into(),
                self.hunger_manager.saturation.load(),
            ))
            .await;
    }

    pub async fn tick_health(&self) {
        let health = self.living_entity.health.load() as i32;
        let food = self.hunger_manager.level.load();
        let saturation = self.hunger_manager.saturation.load();

        let last_health = self.last_sent_health.load(Ordering::Relaxed);
        let last_food = self.last_sent_food.load(Ordering::Relaxed);
        let last_saturation = self.last_food_saturation.load(Ordering::Relaxed);

        if health != last_health || food != last_food || (saturation == 0.0) != last_saturation {
            self.last_sent_health.store(health, Ordering::Relaxed);
            self.last_sent_food.store(food, Ordering::Relaxed);
            self.last_food_saturation
                .store(saturation == 0.0, Ordering::Relaxed);
            self.send_health().await;
        }
    }

    pub async fn set_health(&self, health: f32) {
        self.living_entity.set_health(health).await;
        self.send_health().await;
    }

    pub fn tick_client_load_timeout(&self) {
        if !self.client_loaded.load(Ordering::Relaxed) {
            let timeout = self.client_loaded_timeout.load(Ordering::Relaxed);
            self.client_loaded_timeout
                .store(timeout.saturating_sub(1), Ordering::Relaxed);
        }
    }

    pub async fn kill(&self) {
        self.living_entity.kill().await;
        self.handle_killed().await;
    }

    async fn handle_killed(&self) {
        self.rest_ticks.store(0, Ordering::Relaxed);
        let realm = self.world().await;
        if realm
            .gamerules
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .forgive_dead_players
        {
            for other in realm.entities.read().await.values() {
                if let Some(living) = other.get_living_entity()
                    && living.last_player_hit.load() == Some(self.entity_id())
                    && matches!(
                        living.entity.entity_type.resource_name,
                        "enderman" | "bee" | "wolf" | "iron_golem" | "zombified_piglin" | "piglin"
                    )
                {
                    living.player_hit_ticks.store(0, Ordering::Relaxed);
                    living.last_player_hit.store(None);
                }
            }
        }
        self.increment_stat(
            crate::net::progression::STAT_CUSTOM,
            crate::net::progression::CUSTOM_STAT_DEATHS,
            1,
        )
        .await;
        self.finish_combat(true).await;
        self.reset_camera(false).await;
        self.dismount().await;
        self.living_entity.death_effects().await;
        self.reset_survival_state().await;
        self.stop_eating().await;
        self.draw.lock().await.take();
        self.clear_potion_effects().await;
        self.sync_absorption(0.0).await;

        let world = self.world().await;
        self.bundle_selection
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        self.menus.clear().await;
        let mut temporary_inputs = Vec::new();
        if let Some(id) = self.open_container.swap(None) {
            let (lid, view) = {
                let mut open_containers = world.open_containers.write().await;
                if let Some(container) = open_containers.get_mut(&id) {
                    container.remove_player(self.entity_id());
                }
                let block = open_containers.get(&id).and_then(|c| c.get_block());
                let lid = open_containers
                    .get(&id)
                    .and_then(|view| Some((view.get_location()?, view.get_block()?, view.second)));
                let temporary = block.is_none()
                    || block.is_some_and(|b| {
                        matches!(
                            b.name,
                            "ender_chest"
                                | "enchanting_table"
                                | "crafting_table"
                                | "anvil"
                                | "chipped_anvil"
                                | "damaged_anvil"
                                | "grindstone"
                                | "loom"
                                | "stonecutter"
                                | "lectern"
                                | "beacon"
                                | "smithing_table"
                                | "cartography_table"
                        )
                    });
                let view = if temporary {
                    open_containers.remove(&id)
                } else {
                    None
                };
                (lid, view)
            };
            if let Some((first, b, second)) = lid {
                world.sync_storage_lid(first, &b, second, false).await;
                if b.name == "trapped_chest" {
                    for at in [Some(first), second].into_iter().flatten() {
                        world.update_neighbors(&at, None).await;
                    }
                }
            }
            self.close_container().await;
            if let Some(view) = view {
                temporary_inputs = Self::returnable_inputs(&view).await;
            }
        }
        let (keep_inventory, show_death_messages) = {
            let rules = world.gamerules.read().unwrap_or_else(|e| e.into_inner());
            (rules.keep_inventory, rules.show_death_messages)
        };

        if !keep_inventory {
            let mut dropped_stacks = Vec::new();
            {
                let mut inv = self.inventory.lock().await;
                if let Ok(output) = inv.get_slot(0) {
                    *output = None;
                }
                for slot in 1..=SLOT_OFFHAND {
                    if let Ok(cell) = inv.get_slot(slot)
                        && let Some(stack) = cell.take()
                        && stack.item_count > 0
                    {
                        dropped_stacks.push(stack);
                    }
                }
            }
            if let Some(cursor) = self.carried_item.lock().await.take()
                && cursor.item_count > 0
            {
                dropped_stacks.push(cursor);
            }
            dropped_stacks.extend(
                self.recovered_inputs
                    .lock()
                    .await
                    .drain(..)
                    .filter(|stack| stack.item_count > 0),
            );
            dropped_stacks.extend(
                temporary_inputs
                    .into_iter()
                    .filter(|stack| stack.item_count > 0),
            );

            let origin = self.living_entity.entity.pos.load();
            let drop_pos = Vector3::new(origin.x, origin.y + 0.5, origin.z);
            for stack in dropped_stacks {
                if super::enchanting::level(&stack, "vanishing_curse") > 0 {
                    continue;
                }
                let entity = world.create_entity(drop_pos, EntityType::ITEM);
                let item = Arc::new(ItemEntity::from_stack(entity, stack).await);
                item.get_entity()
                    .set_velocity(Vector3::new(
                        (rand::random::<f64>() - 0.5) * 0.5,
                        0.2 + rand::random::<f64>() * 0.2,
                        (rand::random::<f64>() - 0.5) * 0.5,
                    ))
                    .await;
                world.spawn_entity(item.clone()).await;
                item.send_meta_packet().await;
            }

            let level = self.experience_level.load(Ordering::Relaxed).max(0) as u32;
            let drop_xp = level.saturating_mul(7).min(100);
            if drop_xp > 0 {
                super::experience_orb::ExperienceOrbEntity::spawn(&world, drop_pos, drop_xp).await;
            }
            self.set_experience(0, 0.0, 0).await;
            self.send_inventory().await;
            let air = ItemStack::new(0, pumpkin_data::item::Item::AIR);
            use pumpkin_protocol::client::play::EquipmentSlot;
            self.living_entity
                .send_equipment_changes(&[
                    (EquipmentSlot::MainHand, air.clone()),
                    (EquipmentSlot::OffHand, air.clone()),
                    (EquipmentSlot::Head, air.clone()),
                    (EquipmentSlot::Chest, air.clone()),
                    (EquipmentSlot::Legs, air.clone()),
                    (EquipmentSlot::Feet, air),
                ])
                .await;
        } else {
            let cursor = self.carried_item.lock().await.take();
            let craft_inputs = {
                let mut inv = self.inventory.lock().await;
                if let Ok(output) = inv.get_slot(0) {
                    *output = None;
                }
                (1..=4)
                    .filter_map(|i| inv.get_slot(i).ok()?.take())
                    .collect::<Vec<_>>()
            };
            let mut returned = false;
            for stack in cursor
                .into_iter()
                .chain(craft_inputs)
                .chain(temporary_inputs)
            {
                if stack.item_count > 0 {
                    self.return_stack(stack).await;
                    returned = true;
                }
            }
            if returned {
                self.send_inventory().await;
            }
        }

        let death_message = TextComponent::translate(
            "death.attack.generic",
            [TextComponent::text(self.gameprofile.name.clone())],
        );
        self.set_client_loaded(false);
        self.client
            .enqueue_packet(&CCombatDeath::new(self.entity_id().into(), &death_message))
            .await;
        if show_death_messages {
            world
                .broadcast_packet_all(&CSystemChatMessage::new(&death_message, false))
                .await;
        }
    }

    pub async fn set_gamemode(self: &Arc<Self>, gamemode: GameMode) {
        // We could send the same gamemode without any problems. But why waste bandwidth?
        assert_ne!(
            self.gamemode.load(),
            gamemode,
            "Attempt to set the gamemode to the already current gamemode"
        );
        send_cancellable! {{
            PlayerGamemodeChangeEvent {
                player: self.clone(),
                new_gamemode: gamemode,
                previous_gamemode: self.gamemode.load(),
                cancelled: false,
            };

            'after: {
                let gamemode = event.new_gamemode;
                if gamemode != GameMode::Spectator {
                    self.reset_camera(true).await;
                }
                self.gamemode.store(gamemode);
                self.sync_player_attributes().await;
                {
                    // Use another scope so that we instantly unlock `abilities`.
                    let mut abilities = self.abilities.lock().await;
                    abilities.set_for_gamemode(gamemode);
                };
                self.send_abilities_update().await;

                self.living_entity.entity.invulnerable.store(
                    matches!(gamemode, GameMode::Creative | GameMode::Spectator),
                    std::sync::atomic::Ordering::Relaxed,
                );
                self.living_entity
                    .entity
                    .world
                    .read()
                    .await
                    .broadcast_packet_all(&CPlayerInfoUpdate::new(
                        // TODO: Remove magic number
                        0x04,
                        &[pumpkin_protocol::client::play::Player {
                            uuid: self.gameprofile.id,
                            actions: &[PlayerAction::UpdateGameMode((gamemode as i32).into())],
                        }],
                    ))
                    .await;

                self.client
                    .enqueue_packet(&CGameEvent::new(
                        GameEvent::ChangeGameMode,
                        gamemode as i32 as f32,
                    )).await;
            }
        }}
    }

    /// Send the player's skin layers and used hand to all players.
    pub async fn send_client_information(&self) {
        let config = self.config.lock().await;
        self.living_entity
            .entity
            .send_meta_data(&[
                Metadata::new(17, MetaDataType::Byte, config.skin_parts),
                Metadata::new(18, MetaDataType::Byte, config.main_hand as u8),
            ])
            .await;
    }

    pub async fn can_harvest(&self, block: &BlockState, block_name: &str) -> bool {
        !block.tool_required
            || self
                .inventory
                .lock()
                .await
                .held_item()
                .map_or_else(|| false, |e| e.is_correct_for_drops(block_name))
    }

    pub async fn get_mining_speed(&self, block_name: &str) -> f32 {
        let mut speed = self
            .inventory
            .lock()
            .await
            .get_mining_speed(block_name)
            .await;
        if speed > 1.0
            && let Some(held) = self.inventory.lock().await.held_item()
        {
            let efficiency = super::enchanting::level(held, "efficiency");
            if efficiency > 0 {
                speed += f32::from(efficiency).powi(2) + 1.0;
            }
        }
        // Haste
        if self.living_entity.has_effect(EffectType::Haste).await
            || self
                .living_entity
                .has_effect(EffectType::ConduitPower)
                .await
        {
            speed *= 1.0 + (self.get_haste_amplifier().await + 1) as f32 * 0.2;
        }
        // Fatigue
        if let Some(fatigue) = self
            .living_entity
            .get_effect(EffectType::MiningFatigue)
            .await
        {
            let fatigue_speed = match fatigue.amplifier {
                0 => 0.3,
                1 => 0.09,
                2 => 0.0027,
                _ => 8.1E-4,
            };
            speed *= fatigue_speed;
        }
        let pos = self.position();
        let height = if self.living_entity.entity.sneaking.load(Ordering::Relaxed) {
            1.27
        } else {
            1.62
        };
        if self
            .world()
            .await
            .get_block(&BlockPos::floored(pos.x, pos.y + height, pos.z))
            .await
            .is_ok_and(|b| b.name == "water")
            && !self.inventory.lock().await.armor_slots()[0]
                .is_some_and(|s| super::enchanting::level(s, "aqua_affinity") > 0)
        {
            speed /= 5.;
        }
        if !self.living_entity.entity.on_ground.load(Ordering::Relaxed) {
            speed /= 5.0;
        }
        speed
    }

    async fn get_haste_amplifier(&self) -> u32 {
        let mut i = 0;
        let mut j = 0;
        if let Some(effect) = self.living_entity.get_effect(EffectType::Haste).await {
            i = effect.amplifier;
        }
        if let Some(effect) = self
            .living_entity
            .get_effect(EffectType::ConduitPower)
            .await
        {
            j = effect.amplifier;
        }
        u32::from(i.max(j))
    }

    pub async fn send_message(
        &self,
        message: &TextComponent,
        chat_type: u32,
        sender_name: &TextComponent,
        target_name: Option<&TextComponent>,
    ) {
        self.client
            .enqueue_packet(&CDisguisedChatMessage::new(
                message,
                (chat_type + 1).into(),
                sender_name,
                target_name,
            ))
            .await;
    }

    pub async fn drop_inventory_stack(&self, stack: ItemStack) -> bool {
        if stack.item_count == 0 {
            return false;
        }
        let world = self.world().await;
        let entity = world.create_entity(self.living_entity.entity.pos.load(), EntityType::ITEM);
        let item = Arc::new(ItemEntity::from_stack(entity, stack).await);
        if !world.spawn_entity(item.clone()).await {
            return false;
        }
        item.send_meta_packet().await;
        true
    }

    /// Commit the debit only after the world accepted the drop or merged it.
    pub(crate) async fn drop_from_slot(&self, slot: &mut Option<ItemStack>, whole: bool) {
        let Some(stack) = slot.as_mut() else { return };
        if stack.item_count == 0 {
            return;
        }
        let count = if whole { stack.item_count } else { 1 };
        if self
            .drop_inventory_stack(ItemStack {
                item_count: count,
                ..stack.clone()
            })
            .await
        {
            stack.item_count -= count;
            if stack.item_count == 0 {
                *slot = None;
            }
        }
    }

    pub async fn drop_item(&self, item_id: u16, count: u32) {
        let entity = self
            .world()
            .await
            .create_entity(self.living_entity.entity.pos.load(), EntityType::ITEM);

        // TODO: Merge stacks together
        let item_entity = Arc::new(ItemEntity::new(entity, item_id, count).await);
        self.world().await.spawn_entity(item_entity.clone()).await;
        item_entity.send_meta_packet().await;
    }

    pub async fn drop_held_item(&self, drop_stack: bool) {
        let mut inv = self.inventory.lock().await;
        if let Some(item_stack) = inv.held_item_mut() {
            let drop_amount = if drop_stack { item_stack.item_count } else { 1 };
            if self
                .drop_inventory_stack(ItemStack {
                    item_count: drop_amount,
                    ..item_stack.clone()
                })
                .await
            {
                let item_id = i32::from(item_stack.item.id);
                inv.decrease_current_stack(drop_amount);
                drop(inv);
                self.increment_stat(
                    crate::net::progression::STAT_DROPPED,
                    item_id,
                    i32::from(drop_amount),
                )
                .await;
            } else {
                drop(inv);
                self.send_inventory().await;
            }
        }
    }

    pub async fn send_system_message(&self, text: &TextComponent) {
        self.send_system_message_raw(text, false).await;
    }

    pub async fn send_system_message_raw(&self, text: &TextComponent, overlay: bool) {
        self.client
            .enqueue_packet(&CSystemChatMessage::new(text, overlay))
            .await;
    }

    pub async fn set_tab_list_header_footer(&self, header: &TextComponent, footer: &TextComponent) {
        self.client
            .enqueue_packet(&pumpkin_protocol::client::play::CTabList { header, footer })
            .await;
    }

    pub async fn add_chat_completions(&self, entries: &[String]) {
        if entries.is_empty() {
            return;
        }
        {
            let mut state = self.chat.lock().await;
            for entry in entries {
                if !state.completions.contains(entry) {
                    state.completions.push(entry.clone());
                }
            }
        }
        self.client
            .enqueue_packet(&pumpkin_protocol::client::play::CCustomChatCompletions {
                action: pumpkin_protocol::client::play::ChatCompletionAction::Add,
                entries,
            })
            .await;
    }

    pub async fn remove_chat_completions(&self, entries: &[String]) {
        if entries.is_empty() {
            return;
        }
        {
            let mut state = self.chat.lock().await;
            state.completions.retain(|item| !entries.contains(item));
        }
        self.client
            .enqueue_packet(&pumpkin_protocol::client::play::CCustomChatCompletions {
                action: pumpkin_protocol::client::play::ChatCompletionAction::Remove,
                entries,
            })
            .await;
    }

    pub async fn set_chat_completions(&self, entries: Vec<String>) {
        self.chat.lock().await.completions = entries.clone();
        self.client
            .enqueue_packet(&pumpkin_protocol::client::play::CCustomChatCompletions {
                action: pumpkin_protocol::client::play::ChatCompletionAction::Set,
                entries: &entries,
            })
            .await;
    }

    pub async fn set_display_name(&self, name: Option<TextComponent>) {
        *self.display_name.lock().await = name.clone();
        self.world()
            .await
            .broadcast_packet_all(&CPlayerInfoUpdate::new(
                PlayerAction::UPDATE_DISPLAY_NAME,
                &[pumpkin_protocol::client::play::Player {
                    uuid: self.gameprofile.id,
                    actions: &[PlayerAction::UpdateDisplayName(name.as_ref())],
                }],
            ))
            .await;
    }

    pub async fn set_list_order(&self, order: i32) {
        self.list_order.store(order, Ordering::Relaxed);
        self.world()
            .await
            .broadcast_packet_all(&CPlayerInfoUpdate::new(
                PlayerAction::UPDATE_LIST_ORDER,
                &[pumpkin_protocol::client::play::Player {
                    uuid: self.gameprofile.id,
                    actions: &[PlayerAction::UpdateListOrder(VarInt(order))],
                }],
            ))
            .await;
    }

    pub async fn set_hat_visible(&self, visible: bool) {
        self.show_hat.store(visible, Ordering::Relaxed);
        self.world()
            .await
            .broadcast_packet_all(&CPlayerInfoUpdate::new(
                PlayerAction::UPDATE_HAT,
                &[pumpkin_protocol::client::play::Player {
                    uuid: self.gameprofile.id,
                    actions: &[PlayerAction::UpdateHat(visible)],
                }],
            ))
            .await;
    }

    pub async fn send_latency_update(&self, latency_ms: i32) {
        let clamped = latency_ms.max(0);
        let prev = self.latency.swap(clamped, Ordering::Relaxed);
        if prev != clamped {
            self.world()
                .await
                .broadcast_packet_all(&CPlayerInfoUpdate::new(
                    PlayerAction::UPDATE_LATENCY,
                    &[pumpkin_protocol::client::play::Player {
                        uuid: self.gameprofile.id,
                        actions: &[PlayerAction::UpdateLatency(VarInt(clamped))],
                    }],
                ))
                .await;
        }
    }

    pub async fn tick_experience(&self) {
        let level = self.experience_level.load(Ordering::Relaxed);
        if self.last_sent_xp.load(Ordering::Relaxed) != level {
            let progress = self.experience_progress.load();
            let points = self.experience_points.load(Ordering::Relaxed);

            self.last_sent_xp.store(level, Ordering::Relaxed);

            self.client
                .send_packet_now(&CSetExperience::new(
                    progress.clamp(0.0, 1.0),
                    points.into(),
                    level.into(),
                ))
                .await;
        }
    }

    /// Sets the player's experience level and notifies the client.
    pub async fn set_experience(&self, level: i32, progress: f32, points: i32) {
        // TODO: These should be atomic together, not isolated; make a struct containing these. can cause ABA issues
        self.experience_level.store(level, Ordering::Relaxed);
        self.experience_progress.store(progress.clamp(0.0, 1.0));
        self.experience_points.store(points, Ordering::Relaxed);
        self.last_sent_xp.store(-1, Ordering::Relaxed);
        self.tick_experience().await;

        self.client
            .enqueue_packet(&CSetExperience::new(
                progress.clamp(0.0, 1.0),
                points.into(),
                level.into(),
            ))
            .await;
    }

    /// Sets the player's experience level directly.
    pub async fn set_experience_level(&self, new_level: i32, keep_progress: bool) {
        let progress = self.experience_progress.load();
        let mut points = self.experience_points.load(Ordering::Relaxed);

        // If `keep_progress` is `true` then calculate the number of points needed to keep the same progress scaled.
        if keep_progress {
            // Get our current level
            let current_level = self.experience_level.load(Ordering::Relaxed);
            let current_max_points = experience::points_in_level(current_level);
            // Calculate the max value for the new level
            let new_max_points = experience::points_in_level(new_level);
            // Calculate the scaling factor
            let scale = new_max_points as f32 / current_max_points as f32;
            // Scale the points (Vanilla doesn't seem to recalculate progress so we won't)
            points = (points as f32 * scale) as i32;
        }

        self.set_experience(new_level, progress, points).await;
    }

    pub async fn add_effect(&self, effect: Effect, keep_fading: bool) {
        if !self.living_entity.try_add_effect(effect.clone()).await {
            return;
        }
        let mut flag: i8 = 0;

        if effect.ambient {
            flag |= 1;
        }
        if effect.show_particles {
            flag |= 2;
        }
        if effect.show_icon {
            flag |= 4;
        }
        if keep_fading {
            flag |= 8;
        }
        let effect_id = VarInt(effect.r#type as i32);
        self.client
            .enqueue_packet(&CUpdateMobEffect::new(
                self.entity_id().into(),
                effect_id,
                effect.amplifier.into(),
                effect.duration.into(),
                flag,
            ))
            .await;
        if effect.r#type == pumpkin_data::entity::EffectType::HealthBoost {
            self.sync_player_attributes().await;
        } else if effect.r#type == pumpkin_data::entity::EffectType::Absorption {
            let target = 4.0 * f32::from(effect.amplifier.saturating_add(1));
            if target > self.absorption.load() {
                self.sync_absorption(target).await;
            }
        }
    }

    /// Add experience levels to the player.
    pub async fn add_experience_levels(&self, added_levels: i32) {
        let current_level = self.experience_level.load(Ordering::Relaxed);
        let new_level = current_level.saturating_add(added_levels);
        if new_level < 0 {
            self.set_experience(0, 0.0, 0).await;
            return;
        }
        self.set_experience_level(new_level, true).await;
    }

    /// Set the player's experience points directly. Returns `true` if successful.
    pub async fn set_experience_points(&self, new_points: i32) -> bool {
        let current_points = self.experience_points.load(Ordering::Relaxed);

        if new_points == current_points {
            return true;
        }

        let current_level = self.experience_level.load(Ordering::Relaxed);
        let max_points = experience::points_in_level(current_level);

        if new_points < 0 || new_points > max_points {
            return false;
        }

        let progress = new_points as f32 / max_points as f32;
        self.set_experience(current_level, progress, new_points)
            .await;
        true
    }

    /// Add experience points to the player.
    pub async fn add_experience_points(&self, added_points: i32) {
        let current_level = self.experience_level.load(Ordering::Relaxed);
        let current_points = self.experience_points.load(Ordering::Relaxed);
        let total_exp = experience::points_to_level(current_level).saturating_add(current_points);
        let new_total_exp = total_exp.saturating_add(added_points).max(0);
        let (new_level, new_points) = experience::total_to_level_and_points(new_total_exp);
        let progress = experience::progress_in_level(new_points, new_level);
        self.set_experience(new_level, progress, new_points).await;
    }

    /// Send the player's inventory to the client.
    pub async fn send_inventory(&self) {
        self.set_container_content(None).await;
        let selected = self.inventory.lock().await.selected as i8;
        self.client
            .send_packet_now(&CSetHeldItem::new(selected))
            .await;
    }
}

#[async_trait]
impl NBTStorage for Player {
    async fn write_nbt(&self, nbt: &mut NbtCompound) {
        self.living_entity.write_nbt(nbt).await;
        if let Some((pos, yaw)) = self.respawn.load() {
            nbt.put_bool(
                "PumpkinAnchorSpawn",
                self.anchor_spawn.load(Ordering::Relaxed),
            );
            nbt.put_bool("SpawnForced", yaw.is_some());
            nbt.put_float("SpawnAngle", yaw.unwrap_or_default());
            nbt.put_int("SpawnX", pos.0.x);
            nbt.put_int("SpawnY", pos.0.y);
            nbt.put_int("SpawnZ", pos.0.z);
        }
        self.inventory.lock().await.write_nbt(nbt).await;
        self.save_recipe_book(nbt).await;
        self.progression.lock().await.save_nbt(nbt);
        nbt.put_int(
            "PumpkinTimeSinceRest",
            self.rest_ticks.load(Ordering::Relaxed).min(i32::MAX as u32) as i32,
        );
        if let Some(p) = self.last_portal.load() {
            nbt.put_int("PumpkinPortalX", p.0.x);
            nbt.put_int("PumpkinPortalY", p.0.y);
            nbt.put_int("PumpkinPortalZ", p.0.z);
        }
        nbt.put_int("PumpkinRealm", self.world().await.dimension_type as i32);
        nbt.put_int("XpSeed", self.enchant_seed.load(Ordering::Relaxed));

        self.abilities.lock().await.write_nbt(nbt).await;
        let chest = self.ender_chest.lock().await;
        let items = chest
            .all_slots_ref()
            .iter()
            .enumerate()
            .filter_map(|(slot, item)| {
                let mut data = NbtCompound::new();
                item.as_ref()?.write_item_stack(&mut data);
                data.put_byte("Slot", slot as i8);
                Some(NbtTag::Compound(data))
            })
            .collect();
        nbt.put("EnderItems", NbtTag::List(items));
        drop(chest);

        // Store total XP instead of individual components
        let total_exp = experience::points_to_level(self.experience_level.load(Ordering::Relaxed))
            .saturating_add(self.experience_points.load(Ordering::Relaxed));
        nbt.put_int("XpTotal", total_exp);
        nbt.put_byte("playerGameType", self.gamemode.load() as i8);

        nbt.put_bool(
            "HasPlayedBefore",
            self.has_played_before.load(Ordering::Relaxed),
        );

        // Store food level, saturation, exhaustion, and tick timer
        self.hunger_manager.write_nbt(nbt).await;
    }

    async fn read_nbt(&mut self, nbt: &mut NbtCompound) {
        if let (Some(x), Some(y), Some(z)) = (
            nbt.get_int("PumpkinPortalX"),
            nbt.get_int("PumpkinPortalY"),
            nbt.get_int("PumpkinPortalZ"),
        ) && (-29999984..29999984).contains(&x)
            && (-29999984..29999984).contains(&z)
            && (-64..320).contains(&y)
        {
            self.last_portal.store(Some(BlockPos::new(x, y, z)));
            self.portal_ticks.store(-20, Ordering::Relaxed);
        }
        self.saved_realm = nbt.get_int("PumpkinRealm").unwrap_or(0);
        self.living_entity.read_nbt(nbt).await;
        if let (Some(x), Some(y), Some(z)) = (
            nbt.get_int("SpawnX"),
            nbt.get_int("SpawnY"),
            nbt.get_int("SpawnZ"),
        ) {
            let yaw = nbt.get_bool("SpawnForced").unwrap_or(false).then(|| {
                nbt.get_float("SpawnAngle")
                    .filter(|v| v.is_finite())
                    .unwrap_or_default()
            });
            self.anchor_spawn.store(
                yaw.is_none() && nbt.get_bool("PumpkinAnchorSpawn").unwrap_or(false),
                Ordering::Relaxed,
            );
            self.respawn.store(Some((BlockPos::new(x, y, z), yaw)));
        }
        self.inventory.lock().await.read_nbt(nbt).await;
        self.load_recipe_book(nbt).await;
        self.progression.lock().await.load_nbt(nbt);
        self.rest_ticks.store(
            nbt.get_int("PumpkinTimeSinceRest").unwrap_or(0).max(0) as u32,
            Ordering::Relaxed,
        );
        if let Some(seed) = nbt.get_int("XpSeed") {
            self.enchant_seed.store(seed, Ordering::Relaxed);
        }
        self.abilities.lock().await.read_nbt(nbt).await;
        if let Some(items) = nbt.get_list("EnderItems") {
            let mut chest = self.ender_chest.lock().await;
            let mut slots = chest.all_slots();
            for entry in items {
                if let Some(data) = entry.extract_compound()
                    && let Some(index) = data.get_byte("Slot")
                    && let Some(slot) = slots.get_mut(index as usize)
                {
                    **slot = ItemStack::read_item_stack(data);
                }
            }
        }

        self.gamemode.store(
            GameMode::try_from(nbt.get_byte("playerGameType").unwrap_or(0))
                .unwrap_or(GameMode::Survival),
        );

        self.has_played_before.store(
            nbt.get_bool("HasPlayedBefore").unwrap_or(false),
            Ordering::Relaxed,
        );

        // Load food level, saturation, exhaustion, and tick timer
        self.hunger_manager.read_nbt(nbt).await;

        // Load from total XP
        let total_exp = nbt.get_int("XpTotal").unwrap_or(0);
        let (level, points) = experience::total_to_level_and_points(total_exp);
        let progress = experience::progress_in_level(points, level);
        self.experience_level.store(level, Ordering::Relaxed);
        self.experience_progress.store(progress);
        self.experience_points.store(points, Ordering::Relaxed);
    }
}

#[async_trait]
impl NBTStorage for PlayerInventory {
    async fn write_nbt(&self, nbt: &mut NbtCompound) {
        // Save the selected slot (hotbar)
        nbt.put_int("SelectedItemSlot", self.selected as i32);

        // Create inventory list with the correct capacity (inventory size)
        let mut vec: Vec<NbtTag> = Vec::with_capacity(SLOT_OFFHAND);

        // Helper function to add items to the vector
        let mut add_item = |slot: usize, stack_ref: Option<&ItemStack>| {
            if let Some(stack) = stack_ref {
                let mut item_compound = NbtCompound::new();
                item_compound.put_byte("Slot", slot as i8);
                stack.write_item_stack(&mut item_compound);
                vec.push(NbtTag::Compound(item_compound));
            }
        };

        // Crafting input slots
        for slot in SLOT_CRAFT_INPUT_START..=SLOT_CRAFT_INPUT_END {
            add_item(slot, self.crafting_slots()[slot]);
        }

        // Armor slots
        for slot in SLOT_HELM..=SLOT_BOOT {
            add_item(slot, self.armor_slots()[slot - SLOT_HELM]);
        }

        // Main inventory slots (includes hotbar in the data structure)
        for slot in SLOT_INV_START..=SLOT_HOTBAR_END {
            add_item(slot, self.item_slots()[slot - SLOT_INV_START]);
        }

        // Offhand
        add_item(SLOT_OFFHAND, self.offhand_slot());

        // Save the inventory list
        nbt.put("Inventory", NbtTag::List(vec.into_boxed_slice()));
    }

    async fn read_nbt(&mut self, nbt: &mut NbtCompound) {
        // Read selected hotbar slot
        self.selected = nbt.get_int("SelectedItemSlot").unwrap_or(0).clamp(0, 8) as usize;

        // Process inventory list
        if let Some(inventory_list) = nbt.get_list("Inventory") {
            for tag in inventory_list {
                if let Some(item_compound) = tag.extract_compound() {
                    if let Some(slot_byte) = item_compound.get_byte("Slot") {
                        let slot = slot_byte as usize;
                        if let Some(item_stack) = ItemStack::read_item_stack(item_compound) {
                            let _ = self.set_slot(slot, Some(item_stack), true);
                        }
                    }
                }
            }
        }
    }
}

impl Player {
    pub(crate) async fn take_hit(
        &self,
        amount: f32,
        damage_type: DamageType,
        piercing: bool,
        source: Option<Vector3<f64>>,
    ) -> bool {
        self.take_hit_with_breach(amount, damage_type, piercing, 0, source, 0)
            .await
    }

    pub(crate) async fn take_hit_with_breach(
        &self,
        amount: f32,
        damage_type: DamageType,
        piercing: bool,
        breach: u8,
        source: Option<Vector3<f64>>,
        shield_disable_ticks: u16,
    ) -> bool {
        if matches!(
            self.gamemode.load(),
            GameMode::Creative | GameMode::Spectator
        ) && !matches!(
            damage_type,
            DamageType::OUT_OF_WORLD | DamageType::GENERIC_KILL
        ) {
            return false;
        }
        let world = self.world().await;
        {
            let rules = world.gamerules.read().unwrap_or_else(|e| e.into_inner());
            if (matches!(damage_type, DamageType::FALL | DamageType::ENDER_PEARL)
                && !rules.fall_damage)
                || (matches!(
                    damage_type,
                    DamageType::IN_FIRE
                        | DamageType::ON_FIRE
                        | DamageType::LAVA
                        | DamageType::CAMPFIRE
                        | DamageType::HOT_FLOOR
                ) && !rules.fire_damage)
                || (damage_type == DamageType::DROWN && !rules.drowning_damage)
                || (damage_type == DamageType::FREEZE && !rules.freeze_damage)
                || (damage_type == DamageType::PLAYER_ATTACK
                    && (!rules.pvp || !advanced_config().pvp.enabled))
            {
                return false;
            }
        }
        if !amount.is_finite()
            || amount <= 0.0
            || self.living_entity.health.load() <= 0.0
            || self.living_entity.entity.is_invulnerable_to(&damage_type)
        {
            return false;
        }
        let Some(mitigated) = self
            .mitigate_damage_with_breach(
                amount,
                damage_type,
                piercing,
                breach,
                source,
                shield_disable_ticks,
            )
            .await
        else {
            return false;
        };
        if mitigated <= 0.0 {
            return false;
        }
        world
            .play_sound(
                Sound::EntityPlayerHurt,
                SoundCategory::Players,
                &self.living_entity.entity.pos.load(),
            )
            .await;
        let absorbed = mitigated.min(self.absorption.load());
        if absorbed > 0. {
            self.sync_absorption(self.absorption.load() - absorbed)
                .await;
            if mitigated <= absorbed {
                return true;
            }
        }
        let combat = [
            DamageType::PLAYER_ATTACK,
            DamageType::MOB_ATTACK,
            DamageType::MOB_PROJECTILE,
            DamageType::ARROW,
            DamageType::TRIDENT,
            DamageType::FIREBALL,
            DamageType::THROWN,
        ]
        .contains(&damage_type);
        let remaining = mitigated - absorbed;
        let current_health = self.living_entity.health.load();
        if current_health > 0.0
            && remaining >= current_health
            && self.try_trigger_totem(damage_type).await
        {
            world
                .broadcast_packet_all(&pumpkin_protocol::client::play::CDamageEvent::new(
                    self.entity_id().into(),
                    damage_type.id.into(),
                    None,
                    None,
                    None,
                ))
                .await;
            if advanced_config().pvp.hurt_animation {
                world
                    .broadcast_packet_all(&pumpkin_protocol::client::play::CHurtAnimation::new(
                        VarInt(self.entity_id()),
                        self.living_entity.entity.yaw.load(),
                    ))
                    .await;
            }
            if combat {
                self.enter_combat().await;
            }
            return true;
        }
        let result = self
            .living_entity
            .apply_mitigated_damage(remaining, damage_type)
            .await;
        if result {
            if combat {
                self.enter_combat().await;
            }
            let health = self.living_entity.health.load();
            if health <= 0.0 {
                if combat {
                    self.advancement_event("entity_killed_player", "").await;
                }
                self.handle_killed().await;
            }
        }
        result
    }
}
#[async_trait]
impl EntityBase for Player {
    async fn damage(&self, amount: f32, damage_type: DamageType) -> bool {
        self.take_hit(amount, damage_type, false, None).await
    }
    fn get_entity(&self) -> &Entity {
        &self.living_entity.entity
    }

    fn get_living_entity(&self) -> Option<&LivingEntity> {
        Some(&self.living_entity)
    }
}

impl Player {
    pub async fn close(&self) {
        self.client.close();
        log::debug!("Awaiting tasks for player {}", self.gameprofile.name);
        self.client.await_tasks().await;
        log::debug!(
            "Finished awaiting tasks for client {}",
            self.gameprofile.name
        );
    }

    pub async fn process_packets(self: &Arc<Self>, server: &Arc<Server>) {
        while let Some(packet) = self.client.get_packet().await {
            let packet_result = {
                let _gate = server.checkpoint_gate.read().await;
                self.handle_play_packet(server, &packet).await
            };
            match packet_result {
                Ok(()) => {}
                Err(e) => {
                    if e.is_kick() {
                        if let Some(kick_reason) = e.client_kick_reason() {
                            self.kick(TextComponent::text(kick_reason)).await;
                        } else {
                            self.kick(TextComponent::text(format!(
                                "Error while handling incoming packet {e}"
                            )))
                            .await;
                        }
                    }
                    e.log();
                }
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    pub async fn handle_play_packet(
        self: &Arc<Self>,
        server: &Arc<Server>,
        packet: &RawPacket,
    ) -> Result<(), Box<dyn PumpkinError>> {
        use crate::plugin::{emit, gameplay::*};
        use pumpkin_data::packet::serverbound as ids;
        use pumpkin_protocol::ser::NetworkReadExt;
        if self.client.connection_state.load() == pumpkin_protocol::ConnectionState::Config {
            self.client.handle_packet(server, packet).await?;
            if self.client.connection_state.load() == pumpkin_protocol::ConnectionState::Play {
                let world = self.world().await;
                self.set_client_loaded(false);
                self.unload_watched_chunks(&world).await;
                *self.chunk_manager.lock().await = ChunkManager::new(16);
                if let Some(config) = self.client.config.lock().await.clone() {
                    *self.config.lock().await = config;
                }
                self.wait_for_keep_alive.store(false, Ordering::Release);
                self.last_keep_alive_time.store(Instant::now());
                self.last_sent_xp.store(-1, Ordering::Relaxed);
                world
                    .spawn_player(&pumpkin_config::BASIC_CONFIG, self.clone(), server)
                    .await;
                self.send_health().await;
                self.tick_experience().await;
                self.client.finish_resync();
            }
            return Ok(());
        }
        if packet.id == ids::PLAY_CONFIGURATION_ACKNOWLEDGED {
            if !packet.payload.is_empty() {
                return Err(Box::new(pumpkin_protocol::ser::ReadingError::Message(
                    "Invalid configuration acknowledgement".into(),
                )));
            }
            self.camera.store(None);
            self.combat_time.lock().await.take();
            self.chat.lock().await.reset();
            self.client.acknowledge_configuration(server).await?;
            self.finish_menu(server).await;
            return Ok(());
        }
        if !crate::plugin::network::receive(self, packet).await {
            return Ok(());
        }
        if matches!(
            packet.id,
            ids::PLAY_CONTAINER_CLICK
                | ids::PLAY_CONTAINER_BUTTON_CLICK
                | ids::PLAY_CONTAINER_SLOT_STATE_CHANGED
                | ids::PLAY_PLACE_RECIPE
                | ids::PLAY_RENAME_ITEM
                | ids::PLAY_SELECT_TRADE
                | ids::PLAY_SET_BEACON
                | ids::PLAY_BUNDLE_ITEM_SELECTED
        ) && !self.menu_in_reach(server).await
        {
            self.close_container().await;
            self.finish_menu(server).await;
            self.send_inventory().await;
            return Ok(());
        }
        let mut payload = &packet.payload[..];
        match packet.id {
            ids::PLAY_BLOCK_ENTITY_TAG_QUERY => self.handle_block_entity_tag_query(payload).await?,
            ids::PLAY_CHANGE_DIFFICULTY => self.handle_change_difficulty(payload).await?,
            ids::PLAY_CHAT_ACK => self.handle_chat_ack(payload).await?,
            ids::PLAY_CHAT_SESSION_UPDATE => {
                self.handle_chat_session_update(server, payload).await?;
            }
            ids::PLAY_DEBUG_SAMPLE_SUBSCRIPTION => {
                self.handle_debug_sample_subscription(payload).await?;
            }
            ids::PLAY_ENTITY_TAG_QUERY => self.handle_entity_tag_query(payload).await?,
            ids::PLAY_JIGSAW_GENERATE => self.handle_jigsaw_generate(payload).await?,
            ids::PLAY_LOCK_DIFFICULTY => self.handle_lock_difficulty(payload).await?,
            ids::PLAY_SEEN_ADVANCEMENTS => self.handle_seen_advancements(payload).await?,
            ids::PLAY_SET_COMMAND_BLOCK => self.handle_set_command_block(payload).await?,
            ids::PLAY_SET_COMMAND_MINECART => self.handle_set_command_minecart(payload).await?,
            ids::PLAY_SET_JIGSAW_BLOCK => self.handle_set_jigsaw_block(payload).await?,
            ids::PLAY_SET_STRUCTURE_BLOCK => self.handle_set_structure_block(payload).await?,
            ids::PLAY_TELEPORT_TO_ENTITY => {
                let target = payload.get_uuid()?;
                if payload.is_empty() {
                    self.spectator_teleport(server, target).await;
                }
            }
            ids::PLAY_EDIT_BOOK
            | ids::PLAY_CONTAINER_SLOT_STATE_CHANGED
            | ids::PLAY_PLACE_RECIPE
            | ids::PLAY_RENAME_ITEM
            | ids::PLAY_SELECT_TRADE
            | ids::PLAY_SET_BEACON => self.menu_packet(server, packet.id, payload).await?,
            ids::PLAY_BUNDLE_ITEM_SELECTED => self.handle_bundle_selection(payload).await?,
            ids::PLAY_CHAT_COMMAND_SIGNED => self.handle_signed_command(server, payload).await?,
            ids::PLAY_PONG => self.handle_play_pong(payload).await?,
            ids::PLAY_RESOURCE_PACK => {
                let pack = payload.get_uuid()?;
                let status = payload.get_var_int()?.0;
                if payload.is_empty() && self.client.pack_status(pack, status).await {
                    emit(PlayerResourcePackStatusEvent {
                        player: self.clone(),
                        pack,
                        status,
                    })
                    .await;
                }
            }
            ids::PLAY_CUSTOM_PAYLOAD => {
                let channel = payload.get_string_bounded(32767)?;
                if payload.len() <= 32767 {
                    if matches!(
                        channel.as_str(),
                        "minecraft:register" | "minecraft:unregister"
                    ) && let Ok(names) = std::str::from_utf8(payload)
                    {
                        for name in names
                            .split(char::from(0))
                            .filter(|s| !s.is_empty() && s.len() <= 256)
                            .take(128)
                        {
                            if channel == "minecraft:register" {
                                emit(PlayerRegisterChannelEvent {
                                    player: self.clone(),
                                    channel: name.to_string(),
                                })
                                .await;
                            } else {
                                emit(PlayerUnregisterChannelEvent {
                                    player: self.clone(),
                                    channel: name.to_string(),
                                })
                                .await;
                            }
                        }
                    }
                    emit(PlayerPluginMessageEvent {
                        player: self.clone(),
                        channel,
                        data: packet.payload.slice(packet.payload.len() - payload.len()..),
                    })
                    .await;
                }
            }
            ids::PLAY_PADDLE_BOAT => {
                let left = payload.get_bool()?;
                let right = payload.get_bool()?;
                let id = self.riding.load(Ordering::Relaxed);
                if id >= 0
                    && let Some(t) = self.world().await.get_entity_by_id(id).await
                    && let Some(m) = t.mob()
                    && super::riding::boat(t.get_entity().entity_type.resource_name)
                    && m.ride.lock().await.seats.first() == Some(&self.entity_id())
                {
                    use pumpkin_protocol::client::play::{MetaDataType, Metadata};
                    t.get_entity()
                        .send_meta_data(&[
                            Metadata::new(11, MetaDataType::Boolean, left),
                            Metadata::new(12, MetaDataType::Boolean, right),
                        ])
                        .await;
                    emit(PlayerBoatPaddleEvent {
                        player: self.clone(),
                        left,
                        right,
                    })
                    .await;
                }
            }
            ids::PLAY_RECIPE_BOOK_CHANGE_SETTINGS => {
                let book = payload.get_var_int()?.0;
                let open = payload.get_bool()?;
                let filter = payload.get_bool()?;
                if payload.is_empty() && (0..4).contains(&book) {
                    let ev = emit(PlayerRecipeBookSettingsChangeEvent {
                        player: self.clone(),
                        book,
                        open,
                        filter,
                        cancelled: false,
                    })
                    .await;
                    if !ev.cancelled {
                        self.recipe_settings.lock().await[book as usize] = (ev.open, ev.filter);
                    }
                    self.send_recipe_settings().await;
                }
            }
            ids::PLAY_RECIPE_BOOK_SEEN_RECIPE => {
                let id = payload.get_var_int()?.0;
                if payload.is_empty() && self.mark_recipe_seen(id).await {
                    emit(RecipeBookSeenEvent {
                        player: self.clone(),
                        recipe: id,
                    })
                    .await;
                }
            }
            SConfirmTeleport::PACKET_ID => {
                self.handle_confirm_teleport(SConfirmTeleport::read(payload)?)
                    .await;
            }
            SChatCommand::PACKET_ID => {
                let msg = SChatCommand::read(payload)?;
                self.handle_chat_command(server, &msg).await;
            }
            SChatMessage::PACKET_ID => {
                self.handle_chat_message(SChatMessage::read(payload)?).await;
            }
            SClientInformationPlay::PACKET_ID => {
                let msg = SClientInformationPlay::read(payload)?;
                let changed = self.config.lock().await.locale != msg.locale;
                if changed {
                    emit(PlayerLocaleChangeEvent {
                        player: self.clone(),
                        locale: msg.locale.clone(),
                    })
                    .await;
                }
                self.handle_client_information(msg).await;
            }
            SClientCommand::PACKET_ID => {
                self.handle_client_status(server, SClientCommand::read(payload)?)
                    .await;
            }
            pumpkin_protocol::server::play::SVehicleMove::PACKET_ID => {
                self.move_vehicle(pumpkin_protocol::server::play::SVehicleMove::read(payload)?)
                    .await
            }
            SPlayerInput::PACKET_ID => {
                let mut input = SPlayerInput::read(payload)?.input;
                let previous = self.controls.load(Ordering::Relaxed) as u8;
                let vehicle = self.riding.load(Ordering::Relaxed);
                if vehicle >= 0
                    && previous & 16 == 0
                    && input & 16 != 0
                    && emit(RidableSpacebarEvent {
                        player: self.clone(),
                        vehicle,
                        cancelled: false,
                    })
                    .await
                    .cancelled
                {
                    input &= !16;
                }
                if input != previous {
                    emit(PlayerInputEvent {
                        player: self.clone(),
                        previous,
                        input,
                    })
                    .await;
                }
                self.controls.store(i32::from(input), Ordering::Relaxed);
                if input & 32 != 0 {
                    self.reset_camera(true).await;
                    self.dismount().await;
                }
            }
            SInteract::PACKET_ID => {
                let msg = SInteract::read(payload)?;
                if !self.has_client_loaded()
                    || msg.hand.is_some_and(|h| !(0..=1).contains(&h.0))
                    || msg
                        .target_position
                        .is_some_and(|v| ![v.x, v.y, v.z].into_iter().all(f32::is_finite))
                {
                    return Ok(());
                }
                if self.gamemode.load() != GameMode::Spectator
                    && let Some(hand) = msg.hand
                {
                    let cancelled = if let Some(point) = msg.target_position {
                        emit(PlayerInteractAtEntityEvent {
                            player: self.clone(),
                            entity_id: msg.entity_id.0,
                            point,
                            hand: hand.0,
                            cancelled: false,
                        })
                        .await
                        .cancelled
                    } else {
                        emit(PlayerInteractEntityEvent {
                            player: self.clone(),
                            entity_id: msg.entity_id.0,
                            hand: hand.0,
                            cancelled: false,
                        })
                        .await
                        .cancelled
                    };
                    if cancelled {
                        return Ok(());
                    }
                }
                self.handle_interact(server, msg).await;
            }
            SKeepAlive::PACKET_ID => {
                self.handle_keep_alive(SKeepAlive::read(payload)?).await;
            }
            SClientTickEnd::PACKET_ID => {
                emit(PlayerClientTickEndEvent {
                    player: self.clone(),
                })
                .await;
            }
            SPlayerPosition::PACKET_ID
            | SPlayerPositionRotation::PACKET_ID
            | SPlayerRotation::PACKET_ID
            | SSetPlayerGround::PACKET_ID
                if self.camera.load().is_some() => {}
            SPlayerPosition::PACKET_ID => {
                self.handle_position(SPlayerPosition::read(payload)?).await;
            }
            SPlayerPositionRotation::PACKET_ID => {
                self.handle_position_rotation(SPlayerPositionRotation::read(payload)?)
                    .await;
            }
            SPlayerRotation::PACKET_ID => {
                self.handle_rotation(SPlayerRotation::read(payload)?).await;
            }
            SSetPlayerGround::PACKET_ID => {
                self.handle_player_ground(&SSetPlayerGround::read(payload)?)
                    .await;
            }
            SPickItemFromEntity::PACKET_ID => {
                self.handle_pick_item_from_entity(SPickItemFromEntity::read(payload)?)
                    .await;
            }
            SPickItemFromBlock::PACKET_ID => {
                self.handle_pick_item_from_block(SPickItemFromBlock::read(payload)?)
                    .await;
            }
            SPlayerAbilities::PACKET_ID => {
                let msg = SPlayerAbilities::read(payload)?;
                let flying = msg.flags & 2 != 0;
                let changed = self.abilities.lock().await.flying != flying;
                if changed
                    && emit(PlayerToggleFlightEvent {
                        player: self.clone(),
                        flying,
                        cancelled: false,
                    })
                    .await
                    .cancelled
                {
                    self.send_abilities_update().await;
                    return Ok(());
                }
                self.handle_player_abilities(msg).await;
            }
            SPlayerAction::PACKET_ID => {
                self.clone()
                    .handle_player_action(SPlayerAction::read(payload)?, server)
                    .await;
            }
            SPlayerCommand::PACKET_ID => {
                let msg = SPlayerCommand::read(payload)?;
                if msg.entity_id.0 != self.entity_id() {
                    return Ok(());
                }
                let cancelled = match msg.action.0 {
                    0 | 1 => {
                        emit(PlayerToggleSneakEvent {
                            player: self.clone(),
                            sneaking: msg.action.0 == 0,
                            cancelled: false,
                        })
                        .await
                        .cancelled
                    }
                    3 | 4 => {
                        emit(PlayerToggleSprintEvent {
                            player: self.clone(),
                            sprinting: msg.action.0 == 3,
                            cancelled: false,
                        })
                        .await
                        .cancelled
                    }
                    _ => false,
                };
                if cancelled {
                    return Ok(());
                }
                self.handle_player_command(server, msg).await;
            }
            SPlayerLoaded::PACKET_ID => self.handle_player_loaded(),
            SPlayPingRequest::PACKET_ID => {
                self.handle_play_ping_request(SPlayPingRequest::read(payload)?)
                    .await;
            }
            pumpkin_protocol::server::play::SMenuButton::PACKET_ID => {
                let packet = pumpkin_protocol::server::play::SMenuButton::read(payload)?;
                if packet.window.0 != self.window_id().await
                    || self.open_container.load().is_none()
                    || packet.button.0 < 0
                    || self.gamemode.load() == GameMode::Spectator
                {
                    self.resync_menu(server).await;
                    return Ok(());
                }
                if self.workstation_button(server, packet.button.0).await {
                    return Ok(());
                }
                if packet.button.0 > 2 {
                    self.resync_menu(server).await;
                    return Ok(());
                }
                self.enchant_menu(server, Some((packet.window.0, packet.button.0)))
                    .await;
            }
            SClickContainer::PACKET_ID => {
                let msg = SClickContainer::read(payload)?;
                if emit(InventoryClickEvent {
                    player: self.clone(),
                    window: msg.window_id.0,
                    slot: msg.slot,
                    button: msg.button,
                    cancelled: false,
                })
                .await
                .cancelled
                {
                    self.resync_menu(server).await;
                    return Ok(());
                }
                if self.gamemode.load() == GameMode::Spectator
                    || msg.window_id.0 != self.window_id().await
                {
                    self.resync_menu(server).await;
                    return Ok(());
                }
                self.handle_click_container(server, msg).await?;
                self.enchant_menu(server, None).await;
            }
            SSetHeldItem::PACKET_ID => {
                let msg = SSetHeldItem::read(payload)?;
                let previous = self.inventory.lock().await.selected;
                if (0..=8).contains(&msg.slot)
                    && previous != msg.slot as usize
                    && emit(PlayerItemHeldEvent {
                        player: self.clone(),
                        previous,
                        next: msg.slot as usize,
                        cancelled: false,
                    })
                    .await
                    .cancelled
                {
                    self.client
                        .enqueue_packet(&pumpkin_protocol::client::play::CSetHeldItem::new(
                            previous as i8,
                        ))
                        .await;
                    return Ok(());
                }
                self.handle_set_held_item(msg).await;
            }
            SSetCreativeSlot::PACKET_ID => {
                self.handle_set_creative_slot(SSetCreativeSlot::read(payload)?)
                    .await?;
            }
            SSwingArm::PACKET_ID => {
                let msg = SSwingArm::read(payload)?;
                if !emit(PlayerAnimationEvent {
                    player: self.clone(),
                    hand: msg.hand.0,
                    cancelled: false,
                })
                .await
                .cancelled
                {
                    self.handle_swing_arm(msg).await;
                }
            }
            SUpdateSign::PACKET_ID => {
                let mut msg = SUpdateSign::read(payload)?;
                let ev = emit(SignChangeEvent {
                    player: self.clone(),
                    location: msg.location,
                    front: msg.is_front_text,
                    lines: [msg.line_1, msg.line_2, msg.line_3, msg.line_4],
                    cancelled: false,
                })
                .await;
                if ev.cancelled {
                    return Ok(());
                }
                [msg.line_1, msg.line_2, msg.line_3, msg.line_4] = ev.lines;
                self.handle_sign_update(msg).await;
            }
            SUseItemOn::PACKET_ID => {
                let msg = SUseItemOn::read(payload)?;
                if emit(PlayerInteractEvent {
                    player: self.clone(),
                    hand: msg.hand.0,
                    block: Some(msg.location),
                    face: Some(msg.face.0),
                    cancelled: false,
                })
                .await
                .cancelled
                {
                    self.update_sequence(msg.sequence.0);
                    self.send_inventory().await;
                    return Ok(());
                }
                self.handle_use_item_on(msg, server).await?;
            }
            SUseItem::PACKET_ID => {
                let msg = SUseItem::read(payload)?;
                if emit(PlayerInteractEvent {
                    player: self.clone(),
                    hand: msg.hand.0,
                    block: None,
                    face: None,
                    cancelled: false,
                })
                .await
                .cancelled
                {
                    self.update_sequence(msg.sequence.0);
                    self.send_inventory().await;
                    return Ok(());
                }
                self.handle_use_item(&msg, server).await;
            }
            SCommandSuggestion::PACKET_ID => {
                self.handle_command_suggestion(SCommandSuggestion::read(payload)?, server)
                    .await;
            }
            SPCookieResponse::PACKET_ID => {
                let reply = SPCookieResponse::read(payload)?;
                self.client.cookie_answer(reply.key, reply.payload).await?;
            }
            SCloseContainer::PACKET_ID => {
                let msg = SCloseContainer::read(payload)?;
                if msg.window_id.0 != self.window_id().await {
                    self.resync_menu(server).await;
                    return Ok(());
                }
                emit(InventoryCloseEvent {
                    player: self.clone(),
                    window: msg.window_id.0,
                })
                .await;
                self.finish_menu(server).await;
                self.send_inventory().await;
            }
            SChunkBatch::PACKET_ID => {
                self.handle_chunk_batch(SChunkBatch::read(payload)?).await;
            }
            _ => {
                log::warn!("Failed to handle player packet id {}", packet.id);
                // TODO: We give an error if all play packets are implemented
                //  return Err(Box::new(DeserializerError::UnknownPacket));
            }
        };
        Ok(())
    }
}

#[derive(Debug)]
pub enum TitleMode {
    Title,
    SubTitle,
    ActionBar,
}

/// Represents a player's abilities and special powers.
///
/// This struct contains information about the player's current abilities, such as flight, invulnerability, and creative mode.
pub struct Abilities {
    /// Indicates whether the player is invulnerable to damage.
    pub invulnerable: bool,
    /// Indicates whether the player is currently flying.
    pub flying: bool,
    /// Indicates whether the player is allowed to fly (if enabled).
    pub allow_flying: bool,
    /// Indicates whether the player is in creative mode.
    pub creative: bool,
    /// Indicates whether the player is allowed to modify the world.
    pub allow_modify_world: bool,
    /// The player's flying speed.
    pub fly_speed: f32,
    /// The field of view adjustment when the player is walking or sprinting.
    pub walk_speed: f32,
}

#[async_trait]
impl NBTStorage for Abilities {
    async fn write_nbt(&self, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        let mut component = NbtCompound::new();
        component.put_bool("invulnerable", self.invulnerable);
        component.put_bool("flying", self.flying);
        component.put_bool("mayfly", self.allow_flying);
        component.put_bool("instabuild", self.creative);
        component.put_bool("mayBuild", self.allow_modify_world);
        component.put_float("flySpeed", self.fly_speed);
        component.put_float("walkSpeed", self.walk_speed);
        nbt.put_component("abilities", component);
    }

    async fn read_nbt(&mut self, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        if let Some(component) = nbt.get_compound("abilities") {
            self.invulnerable = component.get_bool("invulnerable").unwrap_or(false);
            self.flying = component.get_bool("flying").unwrap_or(false);
            self.allow_flying = component.get_bool("mayfly").unwrap_or(false);
            self.creative = component.get_bool("instabuild").unwrap_or(false);
            self.allow_modify_world = component.get_bool("mayBuild").unwrap_or(false);
            let defaults = Self::default();
            self.fly_speed = component
                .get_float("flySpeed")
                .unwrap_or(defaults.fly_speed);
            // Earlier builds read the wrong key and persisted zero on logout.
            self.walk_speed = component
                .get_float("walkSpeed")
                .or_else(|| component.get_float("walk_speed"))
                .filter(|speed| speed.is_finite() && *speed > 0.0)
                .unwrap_or(defaults.walk_speed);
        }
    }
}

impl Default for Abilities {
    fn default() -> Self {
        Self {
            invulnerable: false,
            flying: false,
            allow_flying: false,
            creative: false,
            allow_modify_world: true,
            fly_speed: 0.05,
            walk_speed: 0.1,
        }
    }
}

impl Abilities {
    pub fn set_for_gamemode(&mut self, gamemode: GameMode) {
        match gamemode {
            GameMode::Creative => {
                // self.flying = false; // Start not flying
                self.allow_flying = true;
                self.creative = true;
                self.invulnerable = true;
            }
            GameMode::Spectator => {
                self.flying = true;
                self.allow_flying = true;
                self.creative = false;
                self.invulnerable = true;
            }
            _ => {
                self.flying = false;
                self.allow_flying = false;
                self.creative = false;
                self.invulnerable = false;
            }
        }
    }
}

/// Represents the player's dominant hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hand {
    /// Usually the player's off-hand.
    Left,
    /// Usually the player's primary hand.
    Right,
}

pub struct InvalidHand;

impl TryFrom<i32> for Hand {
    type Error = InvalidHand;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Left),
            1 => Ok(Self::Right),
            _ => Err(InvalidHand),
        }
    }
}

/// Represents the player's chat mode settings.
#[derive(Debug, Clone)]
pub enum ChatMode {
    /// Chat is enabled for the player.
    Enabled,
    /// The player should only see chat messages from commands.
    CommandsOnly,
    /// All messages should be hidden.
    Hidden,
}

pub struct InvalidChatMode;

impl TryFrom<i32> for ChatMode {
    type Error = InvalidChatMode;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Enabled),
            1 => Ok(Self::CommandsOnly),
            2 => Ok(Self::Hidden),
            _ => Err(InvalidChatMode),
        }
    }
}

#[cfg(test)]
mod ability_tests {
    use super::*;

    #[tokio::test]
    async fn walking_speed_survives_relogin_and_repairs_old_saves() {
        let mut nbt = NbtCompound::new();
        let original = Abilities {
            walk_speed: 0.14,
            ..Abilities::default()
        };
        original.write_nbt(&mut nbt).await;
        let mut loaded = Abilities::default();
        loaded.read_nbt(&mut nbt).await;
        assert_eq!(loaded.walk_speed, original.walk_speed);
        for speed in [None, Some(0.0), Some(f32::NAN)] {
            let mut nbt = NbtCompound::new();
            let mut abilities = NbtCompound::new();
            if let Some(value) = speed {
                abilities.put_float("walkSpeed", value);
            }
            nbt.put_component("abilities", abilities);
            loaded.read_nbt(&mut nbt).await;
            assert_eq!(loaded.walk_speed, 0.1);
            assert_eq!(loaded.fly_speed, 0.05);
        }
    }
}
