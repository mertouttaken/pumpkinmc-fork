use std::sync::atomic::{AtomicBool, AtomicI16, AtomicU8, AtomicU16, Ordering::Relaxed};

use pumpkin_data::{
    block::Block,
    damage::DamageType,
    entity::{EffectType, EntityStatus},
    item::Item,
    sound::{Sound, SoundCategory},
};
use pumpkin_inventory::player::SLOT_OFFHAND;
use pumpkin_protocol::{
    client::play::{CSetContainerSlot, MetaDataType, Metadata},
    codec::{slot::Slot, var_int::VarInt},
};
use pumpkin_util::{GameMode, math::position::BlockPos};

use crate::{
    block::fixtures::prop,
    entity::{EntityBase, player::Player},
};

pub struct SurvivalState {
    pub air_supply: AtomicI16,
    pub drown_ticks: AtomicU8,
    pub fire_ticks: AtomicI16,
    pub freeze_ticks: AtomicU16,
    pub env_damage_ticks: AtomicU8,
    pub blocking: AtomicBool,
    pub shield_cooldown_ticks: AtomicU16,
    pub on_fire_synced: AtomicBool,
}

impl Default for SurvivalState {
    fn default() -> Self {
        Self {
            air_supply: AtomicI16::new(300),
            drown_ticks: AtomicU8::new(0),
            fire_ticks: AtomicI16::new(0),
            freeze_ticks: AtomicU16::new(0),
            env_damage_ticks: AtomicU8::new(0),
            blocking: AtomicBool::new(false),
            shield_cooldown_ticks: AtomicU16::new(0),
            on_fire_synced: AtomicBool::new(false),
        }
    }
}

impl SurvivalState {
    pub fn reset(&self) {
        self.air_supply.store(300, Relaxed);
        self.drown_ticks.store(0, Relaxed);
        self.fire_ticks.store(0, Relaxed);
        self.freeze_ticks.store(0, Relaxed);
        self.env_damage_ticks.store(0, Relaxed);
        self.blocking.store(false, Relaxed);
        self.shield_cooldown_ticks.store(0, Relaxed);
        self.on_fire_synced.store(false, Relaxed);
    }
}

fn armor_stats(key: &str) -> (f32, f32) {
    match key {
        "leather_helmet" | "leather_boots" => (1.0, 0.0),
        "leather_leggings" => (2.0, 0.0),
        "leather_chestplate" => (3.0, 0.0),
        "golden_boots" | "chainmail_boots" => (1.0, 0.0),
        "golden_helmet" | "chainmail_helmet" | "iron_helmet" | "iron_boots" | "turtle_helmet" => {
            (2.0, 0.0)
        }
        "golden_leggings" => (3.0, 0.0),
        "chainmail_leggings" => (4.0, 0.0),
        "golden_chestplate" | "chainmail_chestplate" | "iron_leggings" => (5.0, 0.0),
        "iron_chestplate" => (6.0, 0.0),
        "diamond_helmet" | "diamond_boots" => (3.0, 2.0),
        "diamond_leggings" => (6.0, 2.0),
        "diamond_chestplate" => (8.0, 2.0),
        "netherite_helmet" | "netherite_boots" => (3.0, 3.0),
        "netherite_leggings" => (6.0, 3.0),
        "netherite_chestplate" => (8.0, 3.0),
        _ => (0.0, 0.0),
    }
}

fn bypasses_armor(dt: DamageType) -> bool {
    matches!(
        dt,
        DamageType::FALL
            | DamageType::DROWN
            | DamageType::STARVE
            | DamageType::IN_WALL
            | DamageType::ON_FIRE
            | DamageType::OUT_OF_WORLD
            | DamageType::GENERIC_KILL
            | DamageType::MAGIC
            | DamageType::WITHER
            | DamageType::FREEZE
            | DamageType::SONIC_BOOM
    )
}

fn is_fire_damage(dt: DamageType) -> bool {
    matches!(
        dt,
        DamageType::IN_FIRE
            | DamageType::ON_FIRE
            | DamageType::LAVA
            | DamageType::HOT_FLOOR
            | DamageType::CAMPFIRE
    )
}

fn is_shield_blockable(dt: DamageType) -> bool {
    matches!(
        dt,
        DamageType::PLAYER_ATTACK
            | DamageType::MOB_ATTACK
            | DamageType::ARROW
            | DamageType::TRIDENT
            | DamageType::MOB_PROJECTILE
            | DamageType::EXPLOSION
            | DamageType::PLAYER_EXPLOSION
            | DamageType::FIREBALL
            | DamageType::THROWN
    )
}

fn is_suffocating_block(block: &Block, solid: bool) -> bool {
    if !solid {
        return false;
    }
    let n = block.name;
    !(n.contains("glass")
        || n.ends_with("_leaves")
        || n.ends_with("_slab")
        || n.ends_with("_stairs")
        || n.ends_with("_fence")
        || n.ends_with("_fence_gate")
        || n.ends_with("_wall")
        || n.ends_with("_door")
        || n.ends_with("_trapdoor")
        || n.ends_with("_bed")
        || n.ends_with("_carpet")
        || n.ends_with("_banner")
        || n.ends_with("_sign")
        || n.ends_with("shulker_box")
        || matches!(
            n,
            "ice"
                | "chest"
                | "trapped_chest"
                | "ender_chest"
                | "hopper"
                | "anvil"
                | "chipped_anvil"
                | "damaged_anvil"
                | "enchanting_table"
                | "brewing_stand"
                | "cauldron"
                | "water_cauldron"
                | "lava_cauldron"
                | "powder_snow_cauldron"
                | "piston"
                | "sticky_piston"
                | "piston_head"
                | "beacon"
                | "lectern"
                | "composter"
                | "farmland"
                | "dirt_path"
                | "soul_sand"
                | "mud"
                | "honey_block"
                | "slime_block"
                | "spawner"
                | "cactus"
        ))
}

impl Player {
    pub async fn start_blocking(&self, slot: usize) {
        if self.survival.shield_cooldown_ticks.load(Relaxed) > 0 {
            return;
        }
        self.survival.blocking.store(true, Relaxed);
        self.hand_animation(if slot == SLOT_OFFHAND { 3 } else { 1 })
            .await;
    }

    pub async fn stop_blocking(&self) {
        if self.survival.blocking.swap(false, Relaxed) {
            self.hand_animation(0).await;
        }
    }

    /// Disables the player's shield for `ticks` (vanilla axe hit = 100 ticks / 5 seconds).
    pub async fn disable_shield(&self, ticks: u16) {
        self.survival.shield_cooldown_ticks.store(ticks, Relaxed);
        self.stop_blocking().await;
        self.begin_cooldown("shield", i32::from(ticks)).await;
        let world = self.world().await;
        world
            .play_sound(
                Sound::ItemShieldBreak,
                SoundCategory::Players,
                &self.position(),
            )
            .await;
        world
            .send_entity_status(&self.living_entity.entity, EntityStatus::BreakShield)
            .await;
    }

    pub async fn reset_survival_state(&self) {
        self.survival.reset();
        let entity = &self.living_entity.entity;
        entity
            .send_meta_data(&[
                Metadata::new(1, MetaDataType::Integer, VarInt(300)),
                Metadata::new(7, MetaDataType::Integer, VarInt(0)),
            ])
            .await;
        entity.set_on_fire(false).await;
    }

    pub async fn tick_survival(&self) {
        let gm = self.gamemode.load();
        if gm == GameMode::Spectator || self.living_entity.health.load() <= 0.0 {
            return;
        }

        let scd = self.survival.shield_cooldown_ticks.load(Relaxed);
        if scd > 0 {
            self.survival.shield_cooldown_ticks.store(scd - 1, Relaxed);
        }

        let cfg = &pumpkin_config::advanced_config().survival;
        let pos = self.position();
        let tick = self.tick_counter.load(Relaxed);

        // Vanilla void damage below Y = -64 (applies to Survival, Adventure, and Creative).
        if cfg.void_damage_enabled && pos.y < -64.0 && tick % 10 == 0 {
            self.damage(4.0, DamageType::OUT_OF_WORLD).await;
            return;
        }

        if gm == GameMode::Creative {
            return;
        }

        let world = self.world().await;
        let entity = &self.living_entity.entity;
        let sneaking = entity.sneaking.load(Relaxed);
        let eye_y = pos.y + if sneaking { 1.27 } else { 1.62 };
        let head_pos = BlockPos::floored(pos.x, eye_y, pos.z);
        let feet_pos = BlockPos::floored(pos.x, pos.y + 0.1, pos.z);
        let below_pos = BlockPos::floored(pos.x, pos.y - 0.1, pos.z);

        // 1. Air supply & drowning
        let head_block_state = world.get_block_and_block_state(&head_pos).await.ok();
        let in_water_head = head_block_state
            .as_ref()
            .is_some_and(|(b, _)| b.id == Block::WATER.id);

        let old_air = self.survival.air_supply.load(Relaxed);
        let mut new_air = old_air;
        if cfg.drowning_enabled && in_water_head {
            let water_breathing = self
                .living_entity
                .get_effect(EffectType::WaterBreathing)
                .await
                .is_some()
                || self
                    .living_entity
                    .get_effect(EffectType::ConduitPower)
                    .await
                    .is_some();
            if !water_breathing {
                let respiration = {
                    let inv = self.inventory.lock().await;
                    inv.armor_slots()[0]
                        .as_ref()
                        .map_or(0, |s| super::enchanting::level(s, "respiration"))
                };
                if respiration == 0 || (rand::random::<u8>() % (respiration + 1)) == 0 {
                    new_air = (old_air - 1).max(-20);
                }
                if new_air <= -20 {
                    new_air = 0;
                    self.damage(2.0, DamageType::DROWN).await;
                }
            }
        } else if old_air < 300 {
            new_air = (old_air + 4).min(300);
        }
        if new_air != old_air {
            self.survival.air_supply.store(new_air, Relaxed);
            entity
                .send_meta_data(&[Metadata::new(
                    1,
                    MetaDataType::Integer,
                    VarInt(i32::from(new_air.max(0))),
                )])
                .await;
        }

        // 2. Feet / body hazards (water extinguish, fire, lava, campfire, cactus, berry, powder snow)
        let feet_block = world.get_block_and_block_state(&feet_pos).await.ok();
        let below_block = world.get_block(&below_pos).await.ok();

        let in_water_feet = feet_block
            .as_ref()
            .is_some_and(|(b, _)| matches!(b.name, "water" | "water_cauldron"));
        let in_powder_snow = feet_block
            .as_ref()
            .is_some_and(|(b, _)| b.name == "powder_snow")
            || head_block_state
                .as_ref()
                .is_some_and(|(b, _)| b.name == "powder_snow");

        // Powder snow freezing
        let old_freeze = self.survival.freeze_ticks.load(Relaxed);
        let new_freeze = if cfg.powder_snow_freezing && in_powder_snow {
            (old_freeze + 1).min(140)
        } else {
            old_freeze.saturating_sub(2)
        };
        if new_freeze != old_freeze {
            self.survival.freeze_ticks.store(new_freeze, Relaxed);
            entity
                .send_meta_data(&[Metadata::new(
                    7,
                    MetaDataType::Integer,
                    VarInt(i32::from(new_freeze)),
                )])
                .await;
        }
        if new_freeze >= 140 && tick % 40 == 0 {
            let wearing_leather = {
                let inv = self.inventory.lock().await;
                inv.armor_slots()
                    .iter()
                    .flatten()
                    .any(|s| s.item.registry_key.starts_with("leather_"))
            };
            if !wearing_leather {
                self.damage(1.0, DamageType::FREEZE).await;
            }
        }

        // Extinguish fire in water
        let mut fire_ticks = self.survival.fire_ticks.load(Relaxed);
        if in_water_feet || in_water_head || in_powder_snow {
            fire_ticks = 0;
        }

        let env_cd = self.survival.env_damage_ticks.load(Relaxed);
        if env_cd > 0 {
            self.survival.env_damage_ticks.store(env_cd - 1, Relaxed);
        }

        if let Some((fb, fs)) = &feet_block {
            match fb.name {
                "lava" if cfg.fire_and_lava_hazards => {
                    fire_ticks = fire_ticks.max(300);
                    if env_cd == 0 {
                        self.survival.env_damage_ticks.store(10, Relaxed);
                        self.damage(4.0, DamageType::LAVA).await;
                    }
                }
                "fire" | "soul_fire" if cfg.fire_and_lava_hazards => {
                    fire_ticks = fire_ticks.max(160);
                    if env_cd == 0 {
                        self.survival.env_damage_ticks.store(10, Relaxed);
                        let dmg = if fb.name == "soul_fire" { 2.0 } else { 1.0 };
                        self.damage(dmg, DamageType::IN_FIRE).await;
                    }
                }
                "campfire" | "soul_campfire"
                    if cfg.fire_and_lava_hazards && prop(fb, fs.id, "lit") == "true" =>
                {
                    if env_cd == 0 {
                        self.survival.env_damage_ticks.store(10, Relaxed);
                        let dmg = if fb.name == "soul_campfire" { 2.0 } else { 1.0 };
                        self.damage(dmg, DamageType::CAMPFIRE).await;
                    }
                }
                "cactus" if cfg.cactus_and_berry_damage => {
                    if env_cd == 0 {
                        self.survival.env_damage_ticks.store(10, Relaxed);
                        self.damage(1.0, DamageType::CACTUS).await;
                    }
                }
                "sweet_berry_bush" if cfg.cactus_and_berry_damage => {
                    if env_cd == 0 {
                        self.survival.env_damage_ticks.store(10, Relaxed);
                        self.damage(1.0, DamageType::SWEET_BERRY_BUSH).await;
                    }
                }
                _ => {}
            }
        }

        if cfg.fire_and_lava_hazards
            && !sneaking
            && below_block
                .as_ref()
                .is_some_and(|b| b.name == "magma_block")
            && self.survival.env_damage_ticks.load(Relaxed) == 0
        {
            let frost_walker = {
                let inv = self.inventory.lock().await;
                inv.armor_slots()[3]
                    .as_ref()
                    .is_some_and(|s| super::enchanting::level(s, "frost_walker") > 0)
            };
            if !frost_walker {
                self.survival.env_damage_ticks.store(10, Relaxed);
                self.damage(1.0, DamageType::HOT_FLOOR).await;
            }
        }

        // Suffocation inside full opaque solid blocks
        if cfg.suffocation_damage
            && let Some((hb, hs)) = &head_block_state
            && is_suffocating_block(hb, hs.is_solid)
            && self.survival.env_damage_ticks.load(Relaxed) == 0
        {
            self.survival.env_damage_ticks.store(10, Relaxed);
            self.damage(1.0, DamageType::IN_WALL).await;
        }

        // On-fire damage tick & metadata sync
        if fire_ticks > 0 {
            fire_ticks -= 1;
            if fire_ticks % 20 == 0 {
                self.damage(1.0, DamageType::ON_FIRE).await;
            }
        }
        self.survival.fire_ticks.store(fire_ticks, Relaxed);
        let is_burning = fire_ticks > 0;
        if self.survival.on_fire_synced.swap(is_burning, Relaxed) != is_burning {
            entity.set_on_fire(is_burning).await;
        }
    }

    /// Applies Fire Resistance immunity, Shield blocking, vanilla Armor + Toughness,
    /// Enchantment Protection Factor (EPF), and Resistance potion mitigation.
    /// Returns `None` if the damage was completely negated (blocked or immune).
    pub async fn mitigate_damage(&self, mut amount: f32, damage_type: DamageType) -> Option<f32> {
        let cfg = &pumpkin_config::advanced_config().survival;

        // Fire Resistance immunity
        if is_fire_damage(damage_type)
            && self
                .living_entity
                .get_effect(EffectType::FireResistance)
                .await
                .is_some()
        {
            return None;
        }

        // Shield blocking
        if cfg.shield_blocking_enabled
            && self.survival.blocking.load(Relaxed)
            && self.survival.shield_cooldown_ticks.load(Relaxed) == 0
            && is_shield_blockable(damage_type)
        {
            self.damage_held_shield(amount).await;
            let world = self.world().await;
            world
                .play_sound(
                    Sound::ItemShieldBlock,
                    SoundCategory::Players,
                    &self.position(),
                )
                .await;
            world
                .send_entity_status(&self.living_entity.entity, EntityStatus::BlockWithShield)
                .await;
            return None;
        }

        // Armor defense + toughness + specialized enchantments
        let (defense, toughness, epf) = {
            let inv = self.inventory.lock().await;
            let mut def = 0.0f32;
            let mut tough = 0.0f32;
            let mut epf = 0u32;
            for stack in inv.armor_slots().iter().flatten() {
                let (d, t) = armor_stats(stack.item.registry_key);
                def += d;
                tough += t;
                if !matches!(
                    damage_type,
                    DamageType::OUT_OF_WORLD | DamageType::GENERIC_KILL | DamageType::STARVE
                ) {
                    epf += u32::from(super::enchanting::level(stack, "protection"));
                    if damage_type == DamageType::FALL {
                        epf += u32::from(super::enchanting::level(stack, "feather_falling")) * 3;
                    } else if is_fire_damage(damage_type) {
                        epf += u32::from(super::enchanting::level(stack, "fire_protection")) * 2;
                    } else if matches!(
                        damage_type,
                        DamageType::EXPLOSION | DamageType::PLAYER_EXPLOSION
                    ) {
                        epf += u32::from(super::enchanting::level(stack, "blast_protection")) * 2;
                    } else if matches!(
                        damage_type,
                        DamageType::ARROW
                            | DamageType::TRIDENT
                            | DamageType::FIREBALL
                            | DamageType::THROWN
                    ) {
                        epf +=
                            u32::from(super::enchanting::level(stack, "projectile_protection")) * 2;
                    }
                }
            }
            (def, tough, epf.min(20))
        };

        if cfg.vanilla_armor_formula && !bypasses_armor(damage_type) && defense > 0.0 {
            self.damage_armor(amount).await;
            let effective_def =
                (defense - (4.0 * amount) / (toughness + 8.0)).clamp(defense / 5.0, 20.0);
            amount *= 1.0 - effective_def / 25.0;
        }

        if epf > 0 {
            amount *= 1.0 - (epf as f32) * 0.04;
        }

        if !matches!(
            damage_type,
            DamageType::OUT_OF_WORLD | DamageType::GENERIC_KILL | DamageType::STARVE
        ) && let Some(res) = self.living_entity.get_effect(EffectType::Resistance).await
        {
            let reduction = (f32::from(res.amplifier + 1) * 0.2).min(0.8);
            amount *= 1.0 - reduction;
        }

        Some(amount.max(0.0))
    }

    /// Consumes a Totem of Undying from main hand or offhand to prevent lethal damage.
    pub async fn try_trigger_totem(&self, damage_type: DamageType) -> bool {
        if !pumpkin_config::advanced_config()
            .survival
            .totem_of_undying_enabled
            || matches!(
                damage_type,
                DamageType::OUT_OF_WORLD | DamageType::GENERIC_KILL
            )
        {
            return false;
        }
        let consumed_slot = {
            let mut inv = self.inventory.lock().await;
            let main_slot = inv.get_selected_slot();
            let mut found = None;
            for slot in [main_slot, SLOT_OFFHAND] {
                if let Ok(cell) = inv.get_slot(slot)
                    && let Some(stack) = cell.as_mut()
                    && stack.item.id == Item::TOTEM_OF_UNDYING.id
                {
                    if stack.item_count > 1 {
                        stack.item_count -= 1;
                    } else {
                        *cell = None;
                    }
                    let data = Slot::from(cell.as_ref());
                    inv.increment_state_id();
                    found = Some((slot, inv.state_id as i32, data));
                    break;
                }
            }
            found
        };

        let Some((slot, state_id, data)) = consumed_slot else {
            return false;
        };

        self.client
            .enqueue_packet(&CSetContainerSlot::new(0, state_id, slot as i16, &data))
            .await;
        self.set_health(1.0).await;
        self.clear_potion_effects().await;
        self.survival.fire_ticks.store(0, Relaxed);
        self.living_entity.entity.set_on_fire(false).await;
        self.receive_effect(EffectType::Regeneration, 900, 1, 1.0)
            .await;
        self.receive_effect(EffectType::Absorption, 100, 1, 1.0)
            .await;
        self.receive_effect(EffectType::FireResistance, 800, 0, 1.0)
            .await;
        self.world()
            .await
            .send_entity_status(&self.living_entity.entity, EntityStatus::UseTotemOfUndying)
            .await;
        true
    }

    /// Applies durability loss to a single inventory slot (honoring Unbreaking and Creative).
    /// Elytra caps at `max - 1` (431) without deleting itself; all other items break with sound.
    pub async fn damage_item_slot(&self, slot: usize, amount: u32, is_armor: bool) {
        if amount == 0 || self.gamemode.load() == GameMode::Creative {
            return;
        }
        let mut broke = false;
        let sync_packet = {
            let mut inv = self.inventory.lock().await;
            let Ok(cell) = inv.get_slot(slot) else {
                return;
            };
            let Some(stack) = cell.as_mut() else {
                return;
            };
            let Some(max) = max_durability(stack.item.registry_key) else {
                return;
            };
            let unbreaking = super::enchanting::level(stack, "unbreaking");
            let mut actual = 0u32;
            for _ in 0..amount {
                let apply = if unbreaking == 0 {
                    true
                } else if is_armor {
                    // Vanilla armor Unbreaking: 60% + 40% / (level + 1)
                    (rand::random::<u16>() % 100) < (60 + 40 / (u16::from(unbreaking) + 1))
                } else {
                    // Vanilla tool/weapon Unbreaking: 1 / (level + 1)
                    (rand::random::<u8>() % (unbreaking + 1)) == 0
                };
                if apply {
                    actual += 1;
                }
            }
            if actual == 0 {
                return;
            }
            let cur = get_item_damage(stack);
            let next = cur.saturating_add(actual);
            if stack.item.id == Item::ELYTRA.id {
                let clamped = next.min(max - 1);
                if clamped == cur {
                    return;
                }
                set_item_damage(stack, clamped);
            } else if next >= max {
                *cell = None;
                broke = true;
            } else {
                set_item_damage(stack, next);
            }
            let data = Slot::from(cell.as_ref());
            inv.increment_state_id();
            Some((inv.state_id as i32, data))
        };

        if let Some((state_id, data)) = sync_packet {
            self.client
                .enqueue_packet(&CSetContainerSlot::new(0, state_id, slot as i16, &data))
                .await;
        }
        if broke {
            self.world()
                .await
                .play_sound(
                    Sound::EntityItemBreak,
                    SoundCategory::Players,
                    &self.position(),
                )
                .await;
        }
    }

    /// Damages all worn armor slots when taking armor-applicable damage (vanilla formula).
    pub async fn damage_armor(&self, raw_damage: f32) {
        if self.gamemode.load() == GameMode::Creative || raw_damage <= 0.0 {
            return;
        }
        let points = (raw_damage / 4.0).floor().max(1.0) as u32;
        for slot in [
            pumpkin_inventory::player::SLOT_HELM,
            pumpkin_inventory::player::SLOT_CHEST,
            pumpkin_inventory::player::SLOT_LEG,
            pumpkin_inventory::player::SLOT_BOOT,
        ] {
            self.damage_item_slot(slot, points, true).await;
        }
    }

    /// Damages the currently held shield (main hand or offhand) when blocking an attack.
    pub async fn damage_held_shield(&self, blocked_damage: f32) {
        if self.gamemode.load() == GameMode::Creative || blocked_damage < 3.0 {
            return;
        }
        let points = 1 + blocked_damage.floor() as u32;
        let shield_slot = {
            let mut inv = self.inventory.lock().await;
            let main = inv.get_selected_slot();
            if inv
                .get_slot(main)
                .ok()
                .and_then(|s| s.as_ref())
                .is_some_and(|s| s.item.id == Item::SHIELD.id)
            {
                Some(main)
            } else if inv
                .get_slot(SLOT_OFFHAND)
                .ok()
                .and_then(|s| s.as_ref())
                .is_some_and(|s| s.item.id == Item::SHIELD.id)
            {
                Some(SLOT_OFFHAND)
            } else {
                None
            }
        };
        if let Some(slot) = shield_slot {
            self.damage_item_slot(slot, points, false).await;
        }
    }

    /// Wears the main-hand tool after breaking a block with `hardness > 0.0`.
    pub async fn wear_held_mining_tool(&self, block_hardness: f32) {
        if block_hardness <= 0.0 || self.gamemode.load() == GameMode::Creative {
            return;
        }
        let wear_info = {
            let inv = self.inventory.lock().await;
            let slot = inv.get_selected_slot();
            inv.held_item().map(|s| {
                let k = s.item.registry_key;
                let cost = if k.ends_with("_sword") || matches!(k, "mace" | "trident") {
                    2
                } else if k.ends_with("_pickaxe")
                    || k.ends_with("_axe")
                    || k.ends_with("_shovel")
                    || k.ends_with("_hoe")
                    || k == "shears"
                {
                    1
                } else {
                    0
                };
                (slot, cost)
            })
        };
        if let Some((slot, cost)) = wear_info
            && cost > 0
        {
            self.damage_item_slot(slot, cost, false).await;
        }
    }

    /// Repairs one randomly chosen equipped Mending item (armor, main hand, or offhand) using XP.
    /// Each 1 XP repairs 2 durability points. Returns remaining XP for the player's XP bar.
    pub async fn apply_mending(&self, xp: i32) -> i32 {
        if xp <= 0 {
            return xp;
        }
        let sync = {
            let mut inv = self.inventory.lock().await;
            let main = inv.get_selected_slot();
            let candidates_slots = [
                pumpkin_inventory::player::SLOT_HELM,
                pumpkin_inventory::player::SLOT_CHEST,
                pumpkin_inventory::player::SLOT_LEG,
                pumpkin_inventory::player::SLOT_BOOT,
                main,
                SLOT_OFFHAND,
            ];
            let mut eligible = Vec::new();
            for slot in candidates_slots {
                if let Ok(Some(stack)) = inv.get_slot(slot).map(|c| c.as_ref())
                    && super::enchanting::level(stack, "mending") > 0
                    && get_item_damage(stack) > 0
                {
                    eligible.push(slot);
                }
            }
            if eligible.is_empty() {
                return xp;
            }
            let chosen = eligible[usize::from(rand::random::<u8>()) % eligible.len()];
            let Ok(cell) = inv.get_slot(chosen) else {
                return xp;
            };
            let Some(stack) = cell.as_mut() else {
                return xp;
            };
            let cur_dmg = get_item_damage(stack);
            let max_repair = (xp as u32).saturating_mul(2);
            let repair = cur_dmg.min(max_repair);
            let new_dmg = cur_dmg - repair;
            set_item_damage(stack, new_dmg);
            let xp_used = repair.div_ceil(2) as i32;
            let data = Slot::from(cell.as_ref());
            inv.increment_state_id();
            (chosen, inv.state_id as i32, data, (xp - xp_used).max(0))
        };

        self.client
            .enqueue_packet(&CSetContainerSlot::new(0, sync.1, sync.0 as i16, &sync.2))
            .await;
        sync.3
    }
}

pub fn get_item_damage(stack: &pumpkin_world::item::ItemStack) -> u32 {
    stack.patch.added.iter().find(|v| v.0 == 3).map_or(0, |v| {
        v.1.iter()
            .take(5)
            .enumerate()
            .fold(0u32, |d, (i, b)| d | (u32::from(b & 127) << (i * 7)))
    })
}

pub fn set_item_damage(stack: &mut pumpkin_world::item::ItemStack, mut value: u32) {
    stack.patch.added.retain(|v| v.0 != 3);
    if value == 0 {
        return;
    }
    let mut buf = Vec::with_capacity(3);
    while value >= 128 {
        buf.push((value as u8) | 128);
        value >>= 7;
    }
    buf.push(value as u8);
    stack.patch.added.push((3, buf));
}

pub fn max_durability(key: &str) -> Option<u32> {
    Some(match key {
        "wooden_sword" | "wooden_pickaxe" | "wooden_axe" | "wooden_shovel" | "wooden_hoe" => 59,
        "stone_sword" | "stone_pickaxe" | "stone_axe" | "stone_shovel" | "stone_hoe" => 131,
        "iron_sword" | "iron_pickaxe" | "iron_axe" | "iron_shovel" | "iron_hoe" => 250,
        "golden_sword" | "golden_pickaxe" | "golden_axe" | "golden_shovel" | "golden_hoe" => 32,
        "diamond_sword" | "diamond_pickaxe" | "diamond_axe" | "diamond_shovel" | "diamond_hoe" => {
            1561
        }
        "netherite_sword" | "netherite_pickaxe" | "netherite_axe" | "netherite_shovel"
        | "netherite_hoe" => 2031,
        "mace" => 500,
        "trident" => 250,
        "bow" => 384,
        "crossbow" => 465,
        "shield" => 336,
        "elytra" => 432,
        "flint_and_steel" | "fishing_rod" | "brush" => 64,
        "shears" => 238,
        "carrot_on_a_stick" => 25,
        "warped_fungus_on_a_stick" => 100,
        "leather_helmet" => 55,
        "leather_chestplate" => 80,
        "leather_leggings" => 75,
        "leather_boots" => 65,
        "golden_helmet" => 77,
        "golden_chestplate" => 112,
        "golden_leggings" => 105,
        "golden_boots" => 91,
        "chainmail_helmet" | "iron_helmet" => 165,
        "chainmail_chestplate" | "iron_chestplate" => 240,
        "chainmail_leggings" | "iron_leggings" => 225,
        "chainmail_boots" | "iron_boots" => 195,
        "turtle_helmet" => 275,
        "diamond_helmet" => 363,
        "diamond_chestplate" => 528,
        "diamond_leggings" => 495,
        "diamond_boots" => 429,
        "netherite_helmet" => 407,
        "netherite_chestplate" => 592,
        "netherite_leggings" => 555,
        "netherite_boots" => 481,
        _ => return None,
    })
}
