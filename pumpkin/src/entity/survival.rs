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
}
