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
    spin: AtomicU16,
    spin_origin: std::sync::Mutex<pumpkin_util::math::vector3::Vector3<f64>>,
    movement: AtomicU16,
    last_step: std::sync::Mutex<Option<(BlockPos, f64, f64)>>,
    pub(super) fast_moving: AtomicBool,
    pub air_supply: AtomicI16,
    pub drown_ticks: AtomicU8,
    pub fire_ticks: AtomicI16,
    pub freeze_ticks: AtomicU16,
    pub env_damage_ticks: AtomicU8,
    pub blocking: AtomicBool,
    raised: std::sync::atomic::AtomicI32,
    pub blocking_offhand: AtomicBool,
    pub shield_cooldown_ticks: AtomicU16,
    pub on_fire_synced: AtomicBool,
}

impl Default for SurvivalState {
    fn default() -> Self {
        Self {
            spin: AtomicU16::new(0),
            spin_origin: std::sync::Mutex::new(pumpkin_util::math::vector3::Vector3::new(
                0., 0., 0.,
            )),
            movement: AtomicU16::new(u16::MAX),
            last_step: Default::default(),
            fast_moving: AtomicBool::new(false),
            air_supply: AtomicI16::new(300),
            drown_ticks: AtomicU8::new(0),
            fire_ticks: AtomicI16::new(0),
            freeze_ticks: AtomicU16::new(0),
            env_damage_ticks: AtomicU8::new(0),
            blocking: AtomicBool::new(false),
            raised: Default::default(),
            blocking_offhand: AtomicBool::new(false),
            shield_cooldown_ticks: AtomicU16::new(0),
            on_fire_synced: AtomicBool::new(false),
        }
    }
}

impl SurvivalState {
    // Keep duration and the launching trident's enchantment together across slot changes.
    pub(super) fn start_spin(&self, impaling: u8, pos: pumpkin_util::math::vector3::Vector3<f64>) {
        *self.spin_origin.lock().unwrap() = pos;
        self.spin.store(u16::from_le_bytes([20, impaling]), Relaxed);
    }

    pub(super) fn spinning(&self) -> bool {
        self.spin.load(Relaxed) != 0
    }

    fn tick_spin(&self) -> Option<u8> {
        let previous = self
            .spin
            .try_update(Relaxed, Relaxed, |value| {
                let [ticks, level] = value.to_le_bytes();
                let remaining = ticks.checked_sub(1)?;
                Some(if remaining == 0 {
                    0
                } else {
                    u16::from_le_bytes([remaining, level])
                })
            })
            .ok()?;
        Some(previous.to_le_bytes()[1])
    }

    pub fn reset(&self) {
        self.spin.store(0, Relaxed);
        self.movement.store(u16::MAX, Relaxed);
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

pub(super) fn armor_stats(key: &str) -> (f32, f32) {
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

pub(super) fn horse_armor_stats(key: &str) -> (f32, f32) {
    match key {
        "leather_horse_armor" => (3.0, 0.0),
        "iron_horse_armor" => (5.0, 0.0),
        "golden_horse_armor" => (7.0, 0.0),
        "diamond_horse_armor" => (11.0, 2.0),
        _ => (0.0, 0.0),
    }
}

/// Vanilla 1.21.4 intrinsic base armor points per mob species (excluding closed Shulker's 20).
pub(super) fn intrinsic_mob_armor(name: &str, spawn_data: i32) -> f32 {
    match name {
        "zombie" | "zombie_villager" | "husk" | "drowned" | "zombified_piglin" => 2.0,
        "wither" => 4.0,
        "magma_cube" => f32::from(spawn_data.clamp(1, 4) as u8) * 3.0,
        "rabbit" if spawn_data == 99 => 8.0,
        _ => 0.0,
    }
}

#[derive(Clone, Copy)]
pub(super) struct ArmorAccum {
    add: f32,
    mult_base: f32,
    mult_total: f32,
}

impl ArmorAccum {
    pub(super) const fn new() -> Self {
        Self {
            add: 0.0,
            mult_base: 0.0,
            mult_total: 1.0,
        }
    }

    #[inline]
    pub(super) fn add(&mut self, value: f32) {
        self.add += value;
    }

    #[inline]
    fn apply(&mut self, op: u32, value: f32) {
        if !value.is_finite() {
            return;
        }
        match op {
            0 => self.add += value,
            1 => self.mult_base += value,
            2 => self.mult_total *= (1.0 + value).max(0.0),
            _ => {}
        }
    }

    #[inline]
    pub(super) fn finish(self, base: f32, max: f32) -> f32 {
        let total = (base + self.add) * (1.0 + self.mult_base).max(0.0) * self.mult_total;
        if total.is_finite() {
            total.clamp(0.0, max)
        } else {
            0.0
        }
    }
}

fn read_varint_u32(cur: &mut &[u8]) -> Option<u32> {
    let mut value = 0u32;
    for shift in (0..=28).step_by(7) {
        let (&b, rest) = cur.split_first()?;
        *cur = rest;
        if shift == 28 && b > 7 {
            return None;
        }
        value |= u32::from(b & 127) << shift;
        if b < 128 {
            return Some(value);
        }
    }
    None
}

fn slot_group_matches(group: u32, slot: pumpkin_protocol::client::play::EquipmentSlot) -> bool {
    use pumpkin_protocol::client::play::EquipmentSlot::*;
    match group {
        0 => true,
        1 => matches!(slot, MainHand),
        2 => matches!(slot, OffHand),
        3 => matches!(slot, MainHand | OffHand),
        4 => matches!(slot, Feet),
        5 => matches!(slot, Legs),
        6 => matches!(slot, Chest),
        7 => matches!(slot, Head),
        8 => matches!(slot, Feet | Legs | Chest | Head),
        9 => matches!(slot, Body),
        _ => false,
    }
}

/// Accumulates armor and armor_toughness from an equipped item, honoring custom
/// Protocol 769 `minecraft:attribute_modifiers` (component 13) overrides/removals.
pub(super) fn accumulate_item_armor(
    stack: &pumpkin_world::item::ItemStack,
    slot: pumpkin_protocol::client::play::EquipmentSlot,
    armor: &mut ArmorAccum,
    toughness: &mut ArmorAccum,
) {
    use pumpkin_protocol::client::play::EquipmentSlot::*;
    if !stack.patch.removed.is_empty() && stack.patch.removed.contains(&13) {
        return;
    }
    if !stack.patch.added.is_empty()
        && let Some((_, bytes)) = stack.patch.added.iter().find(|(k, _)| *k == 13)
    {
        let mut cur = bytes.as_slice();
        let Some(count) = read_varint_u32(&mut cur) else {
            return;
        };
        for _ in 0..count.min(256) {
            let Some(attr_id) = read_varint_u32(&mut cur) else {
                break;
            };
            let Some(id_len) = read_varint_u32(&mut cur) else {
                break;
            };
            let id_len = id_len as usize;
            if cur.len() < id_len + 8 {
                break;
            }
            cur = &cur[id_len..];
            let amount = f64::from_be_bytes([
                cur[0], cur[1], cur[2], cur[3], cur[4], cur[5], cur[6], cur[7],
            ]);
            cur = &cur[8..];
            let Some(op) = read_varint_u32(&mut cur) else {
                break;
            };
            let Some(group) = read_varint_u32(&mut cur) else {
                break;
            };
            if !amount.is_finite() || !slot_group_matches(group, slot) {
                continue;
            }
            match attr_id {
                0 => armor.apply(op, amount as f32),
                1 => toughness.apply(op, amount as f32),
                _ => {}
            }
        }
        return;
    }
    let (d, t) = match slot {
        Feet | Legs | Chest | Head => armor_stats(stack.item.registry_key),
        Body => horse_armor_stats(stack.item.registry_key),
        MainHand | OffHand => (0.0, 0.0),
    };
    if d != 0.0 {
        armor.add(d);
    }
    if t != 0.0 {
        toughness.add(t);
    }
}

pub(super) fn item_provides_armor(
    stack: &pumpkin_world::item::ItemStack,
    slot: pumpkin_protocol::client::play::EquipmentSlot,
) -> bool {
    let mut armor = ArmorAccum::new();
    let mut toughness = ArmorAccum::new();
    accumulate_item_armor(stack, slot, &mut armor, &mut toughness);
    armor.finish(0.0, 30.0) > 0.0
}

pub(super) fn after_armor(amount: f32, defense: f32, toughness: f32, breach: u8) -> f32 {
    if defense <= 0.0 {
        return amount;
    }
    let effective = (defense - 4.0 * amount / (toughness + 8.0)).clamp(defense / 5.0, 20.0);
    let fraction = (effective / 25.0 - 0.15 * f32::from(breach)).clamp(0.0, 1.0);
    amount * (1.0 - fraction)
}

// Keep in sync with the 1.21.4 bypasses_armor damage type tag.
pub(super) fn bypasses_armor(dt: DamageType) -> bool {
    matches!(
        dt,
        DamageType::CRAMMING
            | DamageType::FLY_INTO_WALL
            | DamageType::GENERIC
            | DamageType::DRAGON_BREATH
            | DamageType::STALAGMITE
            | DamageType::OUTSIDE_BORDER
            | DamageType::FALL
            | DamageType::ENDER_PEARL
            | DamageType::DROWN
            | DamageType::STARVE
            | DamageType::IN_WALL
            | DamageType::ON_FIRE
            | DamageType::OUT_OF_WORLD
            | DamageType::GENERIC_KILL
            | DamageType::MAGIC
            | DamageType::INDIRECT_MAGIC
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
    pub(super) fn shield_faces(&self, source: pumpkin_util::math::vector3::Vector3<f64>) -> bool {
        let delta = source.sub(&self.position());
        let yaw = f64::from(self.living_entity.entity.yaw.load()).to_radians();
        self.tick_counter
            .load(Relaxed)
            .wrapping_sub(self.survival.raised.load(Relaxed))
            >= 5
            && delta.z * yaw.cos() - delta.x * yaw.sin() > 1e-7
    }
    pub async fn start_blocking(&self, slot: usize) {
        if self.survival.shield_cooldown_ticks.load(Relaxed) > 0 {
            return;
        }
        self.survival
            .blocking_offhand
            .store(slot == SLOT_OFFHAND, Relaxed);
        if !self.survival.blocking.swap(true, Relaxed) {
            self.survival
                .raised
                .store(self.tick_counter.load(Relaxed), Relaxed);
        }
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
        self.living_entity.fall_distance.store(0.0);
        self.living_entity.time_until_regen.store(0, Relaxed);
        let entity = &self.living_entity.entity;
        entity
            .send_meta_data(&[
                Metadata::new(1, MetaDataType::Integer, VarInt(300)),
                Metadata::new(7, MetaDataType::Integer, VarInt(0)),
            ])
            .await;
        entity.set_on_fire(false).await;
    }

    pub async fn update_fall_distance(&self, delta: f64, grounded: bool) {
        let distance = &self.living_entity.fall_distance;
        if matches!(
            self.gamemode.load(),
            GameMode::Creative | GameMode::Spectator
        ) || self.abilities.lock().await.flying
        {
            distance.store(0.0);
            return;
        }
        if delta < 0.0 {
            distance.store(distance.load() - delta as f32);
        }
        if !grounded {
            return;
        }
        let fall = distance.swap(0.0);
        if fall <= 3.0 {
            return;
        }
        let pos = self.position();
        let feet = BlockPos::floored(pos.x, pos.y, pos.z);
        if self.world().await.get_block(&feet).await.is_ok_and(|b| {
            matches!(
                b.name,
                "water"
                    | "bubble_column"
                    | "powder_snow"
                    | "ladder"
                    | "scaffolding"
                    | "vine"
                    | "cobweb"
            )
        }) {
            return;
        }
        let support = BlockPos::floored(pos.x, pos.y - 0.01, pos.z);
        let multiplier = match self.world().await.get_block(&support).await.map(|b| b.name) {
            Ok("slime_block") if !self.living_entity.entity.sneaking.load(Relaxed) => return,
            Ok("hay_block" | "honey_block") => 0.2,
            Ok(name) if name.ends_with("_bed") => 0.5,
            _ => 1.0,
        };
        let jump = self
            .living_entity
            .get_effect(EffectType::JumpBoost)
            .await
            .map_or(0.0, |e| f32::from(e.amplifier) + 1.0);
        if self
            .damage(((fall - 3.0 - jump) * multiplier).ceil(), DamageType::FALL)
            .await
        {
            self.living_entity
                .entity
                .play_sound(if fall > 4.0 {
                    Sound::EntityGenericBigFall
                } else {
                    Sound::EntityGenericSmallFall
                })
                .await;
        }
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

        self.enchanted_movement().await;
        let entity = &self.living_entity.entity;
        let swimming_pose = matches!(
            entity.pose.load(),
            pumpkin_data::entity::EntityPose::Swimming
        );
        let check_dolphins = tick % 10 == 0 && (swimming_pose || entity.sprinting.load(Relaxed));
        if gm == GameMode::Creative && !check_dolphins {
            return;
        }
        let world = self.world().await;
        let sneaking = entity.sneaking.load(Relaxed);
        let eye_y = pos.y
            + if swimming_pose {
                0.4
            } else if sneaking {
                1.27
            } else {
                1.62
            };
        let head_pos = BlockPos::floored(pos.x, eye_y, pos.z);
        let feet_pos = BlockPos::floored(pos.x, pos.y + 0.1, pos.z);
        let below_pos = BlockPos::floored(pos.x, pos.y - 0.1, pos.z);

        // 1. Air supply & drowning
        let head_block_state = world.get_block_and_block_state(&head_pos).await.ok();
        let head_in_water = head_block_state
            .as_ref()
            .is_some_and(|(b, s)| crate::block::fixtures::contains_water(b, s.id));
        let in_water_head = head_in_water
            && head_block_state
                .as_ref()
                .is_none_or(|(b, _)| b.id != Block::BUBBLE_COLUMN.id);

        // Java clients apply the water drag change from the effect packet.
        // Honor waterlogged cells and 1-block-deep swimming (Swimming pose or submerged feet/head).
        if check_dolphins {
            let submerged = head_in_water
                || (feet_pos != head_pos
                    && crate::entity::ai::path::loaded_state(&world, feet_pos)
                        .await
                        .and_then(|id| {
                            pumpkin_world::block::registry::get_block_by_state_id(id)
                                .map(|b| (b, id))
                        })
                        .is_some_and(|(b, id)| crate::block::fixtures::contains_water(&b, id)));
            if submerged {
                let nearby = {
                    let entities = world.entities.read().await;
                    entities.dolphins().iter().any(|id| {
                        entities.get(id).is_some_and(|d| {
                            let dolphin = d.get_entity();
                            dolphin.pos.load().squared_distance_to_vec(pos) <= 100.
                                && !dolphin.item_traits.get().is_some_and(|t| t.no_ai)
                                && d.get_living_entity().is_some_and(|l| l.health.load() > 0.)
                        })
                    })
                };
                if nearby {
                    self.receive_effect(EffectType::DolphinsGrace, 100, 0, 1.)
                        .await;
                }
            }
        }

        if gm == GameMode::Creative {
            return;
        }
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
                if respiration == 0 || (rand::random::<u16>() % (u16::from(respiration) + 1)) == 0 {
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

        if in_water_feet || in_water_head || in_powder_snow {
            self.living_entity.fall_distance.store(0.0);
        }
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

    pub(super) async fn held_looting(&self) -> u8 {
        self.inventory
            .lock()
            .await
            .held_item()
            .map_or(0, |s| super::enchanting::level(s, "looting"))
    }
    pub(crate) async fn thorns(&self, attacker: &dyn EntityBase) {
        let pieces: Vec<_> = self
            .inventory
            .lock()
            .await
            .armor_slots()
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let stack = (*s)?;
                let level = super::enchanting::level(stack, "thorns");
                (level > 0 && rand::random::<f32>() < 0.15 * f32::from(level))
                    .then(|| (i, stack.clone()))
            })
            .collect();
        for (i, s) in pieces {
            self.damage_matching_slot(pumpkin_inventory::player::SLOT_HELM + i, 2, true, Some(&s))
                .await;
            if attacker
                .damage(f32::from(1 + rand::random::<u8>() % 4), DamageType::THORNS)
                .await
                && let Some(living) = attacker.get_living_entity()
            {
                living.last_player_hit.store(Some(self.entity_id()));
                living.villager_hurt_by(self.gameprofile.id).await;
                living.player_hit_ticks.store(100, Relaxed);
                living.looting.store(self.held_looting().await, Relaxed);
            }
        }
    }
    /// Applies Fire Resistance immunity, Shield blocking, vanilla Armor + Toughness,
    /// Enchantment Protection Factor (EPF), and Resistance potion mitigation.
    /// Returns `None` if the damage was completely negated (blocked or immune).
    pub async fn mitigate_damage(
        &self,
        amount: f32,
        damage_type: DamageType,
        piercing: bool,
        source: Option<pumpkin_util::math::vector3::Vector3<f64>>,
    ) -> Option<f32> {
        self.mitigate_damage_with_breach(amount, damage_type, piercing, 0, source, 0)
            .await
    }

    pub(crate) async fn mitigate_damage_with_breach(
        &self,
        mut amount: f32,
        damage_type: DamageType,
        piercing: bool,
        breach: u8,
        source: Option<pumpkin_util::math::vector3::Vector3<f64>>,
        shield_disable_ticks: u16,
    ) -> Option<f32> {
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
        if !piercing
            && cfg.shield_blocking_enabled
            && self.survival.blocking.load(Relaxed)
            && self.survival.shield_cooldown_ticks.load(Relaxed) == 0
            && is_shield_blockable(damage_type)
            && source.is_some_and(|s| self.shield_faces(s))
            && self.has_active_shield().await
        {
            self.damage_held_shield(amount).await;
            if damage_type == DamageType::ARROW {
                self.grant_advancement("minecraft:story/deflect_arrow", "blocked")
                    .await;
            }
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
            if shield_disable_ticks > 0 {
                self.disable_shield(shield_disable_ticks).await;
            }
            return None;
        }

        if !matches!(
            damage_type,
            DamageType::OUT_OF_WORLD | DamageType::GENERIC_KILL
        ) {
            amount = self.living_entity.damage_after_cooldown(amount)?;
        }
        // Armor defense + toughness + specialized enchantments (honoring component 13 modifiers)
        let (defense, toughness, epf) = {
            use pumpkin_protocol::client::play::EquipmentSlot::{
                Chest, Feet, Head, Legs, MainHand, OffHand,
            };
            let inv = self.inventory.lock().await;
            let mut def = ArmorAccum::new();
            let mut tough = ArmorAccum::new();
            let mut epf = 0u32;
            const ARMOR_SLOTS: [pumpkin_protocol::client::play::EquipmentSlot; 4] =
                [Head, Chest, Legs, Feet];
            for (slot_kind, stack) in ARMOR_SLOTS.into_iter().zip(inv.armor_slots().iter()) {
                let Some(stack) = stack else {
                    continue;
                };
                accumulate_item_armor(stack, slot_kind, &mut def, &mut tough);
                if !matches!(
                    damage_type,
                    DamageType::OUT_OF_WORLD
                        | DamageType::GENERIC_KILL
                        | DamageType::STARVE
                        | DamageType::SONIC_BOOM
                ) {
                    epf += u32::from(super::enchanting::level(stack, "protection"));
                    if matches!(damage_type, DamageType::FALL | DamageType::ENDER_PEARL) {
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
            for (slot_kind, hand_stack) in
                [(MainHand, inv.held_item()), (OffHand, inv.offhand_slot())]
            {
                if let Some(stack) = hand_stack
                    && !stack.patch.added.is_empty()
                {
                    accumulate_item_armor(stack, slot_kind, &mut def, &mut tough);
                }
            }
            (def.finish(0.0, 30.0), tough.finish(0.0, 20.0), epf.min(20))
        };

        if cfg.vanilla_armor_formula && !bypasses_armor(damage_type) && defense > 0.0 {
            self.damage_armor(amount).await;
            amount = after_armor(amount, defense, toughness, breach);
        }

        if epf > 0 {
            amount *= 1.0 - (epf as f32) * 0.04;
        }

        if !matches!(
            damage_type,
            DamageType::OUT_OF_WORLD | DamageType::GENERIC_KILL | DamageType::STARVE
        ) && let Some(res) = self.living_entity.get_effect(EffectType::Resistance).await
        {
            let reduction = ((f32::from(res.amplifier) + 1.0) * 0.2).min(1.0);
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
        self.advancement_event("used_totem", "totem_of_undying")
            .await;
        true
    }

    /// Applies durability loss to a single inventory slot (honoring Unbreaking and Creative).
    /// Elytra caps at `max - 1` (431) without deleting itself; all other items break with sound.
    pub async fn damage_item_slot(&self, slot: usize, amount: u32, is_armor: bool) {
        self.damage_matching_slot(slot, amount, is_armor, None)
            .await;
    }
    pub(super) async fn damage_matching_slot(
        &self,
        slot: usize,
        amount: u32,
        is_armor: bool,
        expected: Option<&pumpkin_world::item::ItemStack>,
    ) {
        if amount == 0 || self.gamemode.load() == GameMode::Creative {
            return;
        }
        let mut broke = None;
        let sync_packet = {
            let mut inv = self.inventory.lock().await;
            let Ok(cell) = inv.get_slot(slot) else {
                return;
            };
            let Some(stack) = cell.as_mut() else {
                return;
            };
            if expected.is_some_and(|s| s != stack) {
                return;
            }
            if is_armor {
                use pumpkin_inventory::player::{SLOT_BOOT, SLOT_CHEST, SLOT_HELM, SLOT_LEG};
                use pumpkin_protocol::client::play::EquipmentSlot::{Chest, Feet, Head, Legs};
                let equip_slot = match slot {
                    SLOT_HELM => Some(Head),
                    SLOT_CHEST => Some(Chest),
                    SLOT_LEG => Some(Legs),
                    SLOT_BOOT => Some(Feet),
                    _ => None,
                };
                if !equip_slot.is_some_and(|s| item_provides_armor(stack, s)) {
                    return;
                }
            }
            let Some(max) = durability_limit(stack) else {
                return;
            };
            let cur = get_item_damage(stack);
            let unbreaking = super::enchanting::level(stack, "unbreaking");
            let mut actual = amount;
            if unbreaking > 0 {
                use rand::Rng;
                let mut rng = rand::thread_rng();
                actual = 0;
                // Stop rolling once the item would break, even for extreme damage.
                for _ in 0..amount {
                    if (is_armor && rng.gen_ratio(3, 5))
                        || rng.gen_ratio(1, u32::from(unbreaking) + 1)
                    {
                        actual += 1;
                        if actual >= max.saturating_sub(cur) {
                            break;
                        }
                    }
                }
            }
            if actual == 0 {
                return;
            }
            let next = cur.saturating_add(actual);
            if stack.item.id == Item::ELYTRA.id {
                let clamped = next.min(max - 1);
                if clamped == cur {
                    return;
                }
                set_item_damage(stack, clamped);
            } else if next >= max {
                broke = Some(i32::from(stack.item.id));
                *cell = None;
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
        if let Some(id) = broke {
            self.increment_stat(crate::net::progression::STAT_BROKEN, id, 1)
                .await;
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

    pub(super) async fn has_active_shield(&self) -> bool {
        if !self.survival.blocking.load(Relaxed) {
            return false;
        }
        if self
            .hand_stack(i32::from(self.survival.blocking_offhand.load(Relaxed)))
            .await
            .is_some_and(|(_, s)| s.item.id == Item::SHIELD.id)
        {
            return true;
        }
        self.stop_blocking().await;
        false
    }

    pub(super) async fn damage_held_shield(&self, blocked_damage: f32) {
        if blocked_damage < 3.0 {
            return;
        }
        let points = (blocked_damage.floor() as u32).saturating_add(1);
        if let Some((slot, stack)) = self
            .hand_stack(i32::from(self.survival.blocking_offhand.load(Relaxed)))
            .await
            && stack.item.id == Item::SHIELD.id
        {
            self.damage_matching_slot(slot, points, false, Some(&stack))
                .await;
            self.has_active_shield().await;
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
                (slot, cost, s.clone())
            })
        };
        if let Some((slot, cost, expected)) = wear_info
            && cost > 0
        {
            self.damage_matching_slot(slot, cost, false, Some(&expected))
                .await;
        }
    }

    /// Repairs equipped Mending items in random order (armor, main hand, or offhand) using XP.
    /// Each 1 XP repairs 2 durability points. Returns remaining XP for the player's XP bar.
    pub async fn apply_mending(&self, mut xp: i32) -> i32 {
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
                    && durability_limit(stack).is_some()
                    && super::enchanting::level(stack, "mending") > 0
                    && get_item_damage(stack) > 0
                {
                    eligible.push(slot);
                }
            }
            use rand::seq::SliceRandom;
            eligible.shuffle(&mut rand::thread_rng());
            let mut updates = Vec::new();
            for slot in eligible {
                if xp == 0 {
                    break;
                }
                let Ok(cell) = inv.get_slot(slot) else {
                    continue;
                };
                let Some(stack) = cell.as_mut() else {
                    continue;
                };
                let damage = get_item_damage(stack);
                let ratio = u32::from(
                    pumpkin_config::advanced_config()
                        .gameplay
                        .mending_xp_to_durability_ratio
                        .max(1),
                );
                let repair = damage.min((xp as u32).saturating_mul(ratio));
                set_item_damage(stack, damage - repair);
                xp -= (repair / ratio) as i32;
                let data = Slot::from(cell.as_ref());
                inv.increment_state_id();
                updates.push((slot, inv.state_id as i32, data));
            }
            updates
        };
        for (slot, state, data) in sync {
            self.client
                .enqueue_packet(&CSetContainerSlot::new(0, state, slot as i16, &data))
                .await;
        }
        xp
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
    stack.patch.removed.retain(|id| *id != 3);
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

pub(crate) fn durability_limit(stack: &pumpkin_world::item::ItemStack) -> Option<u32> {
    if stack.patch.added.iter().any(|v| v.0 == 4) || stack.patch.removed.contains(&2) {
        return None;
    }
    stack
        .item
        .components
        .max_damage
        .filter(|d| *d > 0)
        .map(u32::from)
}

impl Player {
    async fn enchanted_movement(&self) {
        use super::enchanting::level;
        use pumpkin_protocol::client::play::tracking::CAttributes;
        let entity = &self.living_entity.entity;
        let pos = self.position();
        let at = BlockPos::floored(pos.x, pos.y - 0.1, pos.z);
        let previous = self
            .survival
            .last_step
            .lock()
            .unwrap()
            .replace((at, pos.x, pos.z));
        let moved = previous.is_none_or(|(block, _, _)| block != at);
        // Compare horizontal travel over a tick with ordinary walking speed.
        self.survival.fast_moving.store(
            previous.is_some_and(|(_, x, z)| (x - pos.x).hypot(z - pos.z) > 0.22),
            Relaxed,
        );
        let (swift, depth, soul, frost, aqua) = {
            let inv = self.inventory.lock().await;
            let armor = inv.armor_slots();
            let lvl = |i: usize, k| armor[i].map_or(0, |s| level(s, k));
            (
                lvl(2, "swift_sneak").min(3),
                lvl(3, "depth_strider").min(3),
                lvl(3, "soul_speed").min(3),
                lvl(3, "frost_walker").min(2),
                lvl(0, "aqua_affinity") > 0,
            )
        };
        let world = self.world().await;
        let soul = if soul > 0
            && world
                .get_block(&at)
                .await
                .is_ok_and(|b| matches!(b.name, "soul_sand" | "soul_soil"))
        {
            soul
        } else {
            0
        };
        let key = u16::from(swift)
            | (u16::from(depth) << 2)
            | (u16::from(soul) << 4)
            | (u16::from(aqua) << 6);
        if self.survival.movement.swap(key, Relaxed) != key {
            let speed = if soul == 0 {
                0.1
            } else {
                0.1 + 0.03 * (1. + 0.35 * f64::from(soul))
            };
            let props = [
                (VarInt(21), speed, VarInt(0)),
                (VarInt(20), if soul > 0 { 1. } else { 0. }, VarInt(0)),
                (VarInt(25), 0.3 + 0.15 * f64::from(swift), VarInt(0)),
                (VarInt(31), f64::from(depth) / 3., VarInt(0)),
                (VarInt(28), if aqua { 1. } else { 0.2 }, VarInt(0)),
            ];
            self.client
                .enqueue_packet(&CAttributes {
                    id: self.entity_id().into(),
                    count: props.len().into(),
                    properties: &props,
                })
                .await;
        }
        if let Some(impaling) = self.survival.tick_spin() {
            use super::ai::goal::target_goal::{segment_entry, visible};
            if !self.survival.spinning() {
                self.hand_animation(0).await;
            }
            let start = std::mem::replace(&mut *self.survival.spin_origin.lock().unwrap(), pos);
            let from = start.add_raw(0., 0.6, 0.);
            let to = pos.add_raw(0., 0.6, 0.);
            if start.squared_distance_to_vec(pos) > 64. || !visible(&world, from, to).await {
                self.survival.spin.store(0, Relaxed);
                self.hand_animation(0).await;
                return;
            }
            let mut candidates: Vec<std::sync::Arc<dyn EntityBase>> = world
                .entities
                .read()
                .await
                .values()
                .filter(|t| {
                    t.get_entity().pos.load().squared_distance_to_vec(pos) < 144.
                        && t.get_living_entity().is_some_and(|l| l.health.load() > 0.)
                })
                .cloned()
                .collect();
            if world
                .gamerules
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .pvp
                && pumpkin_config::advanced_config().pvp.enabled
            {
                for player in world.nearby_player_list(pos, 10.).await {
                    if player.entity_id() != self.entity_id()
                        && player.living_entity.health.load() > 0.
                        && matches!(
                            player.gamemode.load(),
                            GameMode::Adventure | GameMode::Survival
                        )
                    {
                        candidates.push(player);
                    }
                }
            }
            let target = candidates
                .into_iter()
                .filter_map(|t| {
                    let bounds = t.get_entity().bounding_box.load().expand(0.3, 0.6, 0.3);
                    Some((segment_entry(from, to, &bounds)?, t))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((entry, target)) = target {
                self.survival.spin.store(0, Relaxed);
                self.hand_animation(0).await;
                let hit = from.add(&to.sub(&from).multiply(entry, entry, entry));
                if !visible(
                    &world,
                    hit,
                    target.get_entity().pos.load().add_raw(0., 0.4, 0.),
                )
                .await
                {
                    return;
                }
                let motion = entity.velocity.load();
                entity.set_velocity(motion.multiply(-0.2, -0.2, -0.2)).await;
                if let Some(player) = world.get_player_by_id(target.get_entity().entity_id).await {
                    if player
                        .take_hit(8., DamageType::PLAYER_ATTACK, false, Some(self.position()))
                        .await
                    {
                        player.thorns(self).await;
                    }
                } else {
                    let bonus = super::enchanting::impaling_bonus(
                        target.get_entity().entity_type.resource_name,
                        impaling,
                    );
                    if target.damage(8. + bonus, DamageType::PLAYER_ATTACK).await
                        && let Some(living) = target.get_living_entity()
                    {
                        living.last_player_hit.store(Some(self.entity_id()));
                        living.villager_hurt_by(self.gameprofile.id).await;
                        living.player_hit_ticks.store(100, Relaxed);
                        living.looting.store(self.held_looting().await, Relaxed);
                    }
                }
            } else {
                // A client stops at the wall, so the last received position does not
                // cross it. Probe just beyond the body along the launch direction.
                let velocity = entity.velocity.load();
                let horizontal = velocity.x.hypot(velocity.z);
                if horizontal > 0.01 {
                    let probe = pumpkin_util::math::vector3::Vector3::new(
                        0.05 * velocity.x / horizontal,
                        0.,
                        0.05 * velocity.z / horizontal,
                    );
                    if let Some((next, _, _)) =
                        super::ai::path::resolve_loaded(&world, entity, pos, probe, false).await
                        && next.squared_distance_to_vec(pos.add(&probe)) > 1e-8
                    {
                        self.survival.spin.store(0, Relaxed);
                        self.hand_animation(0).await;
                    }
                }
            }
        }
        if !moved || !entity.on_ground.load(Relaxed) {
            return;
        }
        if soul > 0 && rand::random::<f32>() < 0.04 {
            self.damage_item_slot(pumpkin_inventory::player::SLOT_BOOT, 1, true)
                .await;
        }
        if frost == 0 {
            return;
        }
        let r = 2 + i32::from(frost);
        // Only collect nearby bounds once and only if a freeze candidate exists.
        let region = pumpkin_util::math::boundingbox::BoundingBox::from_block_raw(&at).expand(
            f64::from(r),
            0.,
            f64::from(r),
        );
        let mut nearby = None;
        for x in -r..=r {
            for z in -r..=r {
                if x * x + z * z > r * r {
                    continue;
                }
                let p = BlockPos::new(at.0.x + x, at.0.y, at.0.z + z);
                if super::ai::path::loaded_state(&world, p).await
                    != Some(Block::WATER.default_state_id)
                    || super::ai::path::loaded_state(&world, p.up()).await != Some(0)
                {
                    continue;
                }
                let cell_box = pumpkin_util::math::boundingbox::BoundingBox::from_block_raw(&p);
                if nearby.is_none() {
                    let mut bounds = world
                        .entities
                        .read()
                        .await
                        .values()
                        .filter(|e| {
                            crate::entity::riding::vehicle(e.get_entity().entity_type.resource_name)
                                || e.get_living_entity().is_some_and(|l| l.health.load() > 0.)
                        })
                        .map(|e| e.get_entity().bounding_box.load())
                        .filter(|b| b.intersects(&region))
                        .collect::<Vec<_>>();
                    bounds.extend(
                        world
                            .players
                            .read()
                            .await
                            .values()
                            .filter(|pl| {
                                pl.gamemode.load() != GameMode::Spectator
                                    && pl.living_entity.health.load() > 0.
                            })
                            .map(|pl| pl.get_entity().bounding_box.load())
                            .filter(|b| b.intersects(&region)),
                    );
                    nearby = Some(bounds);
                }
                let occupied = nearby
                    .as_ref()
                    .is_some_and(|bounds| bounds.iter().any(|b| b.intersects(&cell_box)));
                if !occupied
                    && world
                        .commit_block_group(
                            &std::collections::HashMap::from([
                                (p, Block::WATER.default_state_id),
                                (p.up(), 0),
                            ]),
                            &[(p, Block::FROSTED_ICE.default_state_id)],
                            crate::world::BlockFlags::NOTIFY_ALL,
                        )
                        .await
                {
                    world
                        .schedule_block_tick(
                            &Block::FROSTED_ICE,
                            p,
                            60 + rand::random::<u16>() % 61,
                            pumpkin_world::chunk::TickPriority::Normal,
                        )
                        .await;
                }
            }
        }
    }
}
