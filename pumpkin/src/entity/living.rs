use std::sync::atomic::AtomicU8;
use std::{collections::HashMap, sync::atomic::AtomicI32};

use crate::server::Server;
use async_trait::async_trait;
use crossbeam::atomic::AtomicCell;
use pumpkin_config::advanced_config;
use pumpkin_data::damage::DamageType;
use pumpkin_data::entity::{EffectType, EntityStatus};
use pumpkin_nbt::tag::NbtTag;
use pumpkin_protocol::client::play::{CHurtAnimation, CTakeItemEntity};
use pumpkin_protocol::codec::var_int::VarInt;
use pumpkin_protocol::{
    client::play::{CDamageEvent, CSetEquipment, EquipmentSlot, MetaDataType, Metadata},
    codec::slot::Slot,
};
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::item::ItemStack;
use tokio::sync::Mutex;

use super::EntityBase;
use super::{Entity, EntityId, NBTStorage, effect::Effect};

/// Represents a living entity within the game world.
///
/// This struct encapsulates the core properties and behaviors of living entities, including players, mobs, and other creatures.
pub struct LivingEntity {
    /// The underlying entity object, providing basic entity information and functionality.
    pub entity: Entity,
    /// The last known position of the entity.
    pub last_pos: AtomicCell<Vector3<f64>>,
    /// Tracks the remaining time until the entity can regenerate health.
    pub time_until_regen: AtomicI32,
    /// Stores the amount of damage the entity last received.
    pub last_damage_taken: AtomicCell<f32>,
    /// The current health level of the entity.
    pub health: AtomicCell<f32>,
    pub(crate) health_bonus: AtomicCell<f32>,
    pub death_time: AtomicU8,
    pub(super) looting: AtomicU8,
    pub(super) burning: std::sync::atomic::AtomicU16,
    pub(super) player_hit_ticks: AtomicU8,
    pub(super) last_player_hit: AtomicCell<Option<i32>>,
    /// The distance the entity has been falling.
    pub fall_distance: AtomicCell<f32>,
    pub active_effects: Mutex<HashMap<EffectType, Effect>>,
    pub(crate) has_effects: std::sync::atomic::AtomicBool,
}
impl LivingEntity {
    pub fn new(entity: Entity) -> Self {
        let health = entity.entity_type.max_health.unwrap_or(20.0);
        Self {
            entity,
            last_pos: AtomicCell::new(Vector3::new(0.0, 0.0, 0.0)),
            time_until_regen: AtomicI32::new(0),
            last_damage_taken: AtomicCell::new(0.0),
            health: AtomicCell::new(health),
            health_bonus: AtomicCell::new(0.),
            fall_distance: AtomicCell::new(0.0),
            death_time: AtomicU8::new(0),
            looting: AtomicU8::new(0),
            burning: std::sync::atomic::AtomicU16::new(0),
            player_hit_ticks: AtomicU8::new(0),
            last_player_hit: AtomicCell::new(None),
            active_effects: Mutex::new(HashMap::new()),
            has_effects: std::sync::atomic::AtomicBool::new(false),
        }
    }

    pub async fn send_equipment_changes(&self, equipment: &[(EquipmentSlot, ItemStack)]) {
        let equipment: Vec<(EquipmentSlot, Slot)> = equipment
            .iter()
            .map(|(slot, stack)| (*slot, Slot::from(stack)))
            .collect();
        self.entity
            .world
            .read()
            .await
            .broadcast_packet_except(
                &[self.entity.entity_uuid],
                &CSetEquipment::new(self.entity_id().into(), equipment),
            )
            .await;
    }

    /// Picks up and Item entity or XP Orb
    pub async fn pickup(&self, item: &Entity, stack_amount: u32) {
        // TODO: Only nearby
        self.entity
            .world
            .read()
            .await
            .broadcast_packet_all(&CTakeItemEntity::new(
                item.entity_id.into(),
                self.entity.entity_id.into(),
                stack_amount.into(),
            ))
            .await;
    }

    pub fn set_pos(&self, position: Vector3<f64>) {
        self.last_pos.store(self.entity.pos.load());
        self.entity.set_pos(position);
    }

    pub async fn heal(&self, additional_health: f32) {
        assert!(additional_health > 0.0);
        let next = (self.health.load() + additional_health).min(self.max_health());
        self.set_health(next).await;
    }

    pub async fn set_health(&self, health: f32) {
        self.health.store(health);
        // Boats and carts use integer hurt direction at index 9, not living health.
        if super::riding::vehicle(self.entity.entity_type.resource_name) {
            self.entity
                .send_meta_data(&[Metadata::new(
                    8,
                    MetaDataType::Integer,
                    pumpkin_protocol::codec::var_int::VarInt(10),
                )])
                .await;
            self.entity
                .send_meta_data(&[Metadata::new(
                    10,
                    MetaDataType::Float,
                    (4.0 - health).max(0.) * 10.,
                )])
                .await;
            return;
        }
        // tell everyone entities health changed
        self.entity
            .send_meta_data(&[Metadata::new(9, MetaDataType::Float, health)])
            .await;
    }

    pub const fn entity_id(&self) -> EntityId {
        self.entity.entity_id
    }

    pub async fn damage_with_context(
        &self,
        amount: f32,
        damage_type: DamageType,
        position: Option<Vector3<f64>>,
        source: Option<&Entity>,
        cause: Option<&Entity>,
    ) -> bool {
        let Some(amount) = self.adjust_damage(amount, damage_type).await else {
            return false;
        };
        self.apply_damage(amount, damage_type, position, source, cause)
            .await
    }
    pub(super) async fn adjust_damage(&self, amount: f32, damage_type: DamageType) -> Option<f32> {
        self.damage_multiplier(damage_type)
            .await
            .map(|factor| amount * factor)
    }

    pub(super) async fn damage_multiplier(&self, damage_type: DamageType) -> Option<f32> {
        // Check invulnerability before applying damage
        if self.entity.is_invulnerable_to(&damage_type) {
            return None;
        }
        if !self.has_effects.load(std::sync::atomic::Ordering::Relaxed) {
            return Some(1.0);
        }

        let effects = self.active_effects.lock().await;
        if effects.contains_key(&EffectType::FireResistance)
            && [
                DamageType::LAVA,
                DamageType::ON_FIRE,
                DamageType::IN_FIRE,
                DamageType::CAMPFIRE,
            ]
            .contains(&damage_type)
        {
            return None;
        }
        Some(effects.get(&EffectType::Resistance).map_or(1.0, |res| {
            (1.0 - 0.2 * (1.0 + f32::from(res.amplifier))).max(0.)
        }))
    }

    async fn apply_damage(
        &self,
        amount: f32,
        damage_type: DamageType,
        position: Option<Vector3<f64>>,
        source: Option<&Entity>,
        cause: Option<&Entity>,
    ) -> bool {
        if !amount.is_finite() || amount <= 0.0 || self.health.load() <= 0.0 {
            return false;
        }
        self.entity
            .world
            .read()
            .await
            .broadcast_packet_all(&CDamageEvent::new(
                self.entity.entity_id.into(),
                damage_type.id.into(),
                source.map(|e| e.entity_id.into()),
                cause.map(|e| e.entity_id.into()),
                position,
            ))
            .await;

        if damage_type == DamageType::PLAYER_ATTACK
            || source
                .into_iter()
                .chain(cause)
                .any(|e| e.entity_type == pumpkin_data::entity::EntityType::PLAYER)
        {
            self.last_player_hit.store(
                source
                    .into_iter()
                    .chain(cause)
                    .find(|e| e.entity_type == pumpkin_data::entity::EntityType::PLAYER)
                    .map(|e| e.entity_id),
            );
            self.looting.store(0, std::sync::atomic::Ordering::Relaxed);
            self.player_hit_ticks
                .store(100, std::sync::atomic::Ordering::Relaxed);
        }
        self.infested_hit().await;
        let new_health = (self.health.load() - amount).max(0.0);

        if new_health == 0.0 {
            if matches!(
                damage_type,
                DamageType::LAVA | DamageType::IN_FIRE | DamageType::ON_FIRE
            ) {
                self.burning
                    .fetch_max(1, std::sync::atomic::Ordering::Relaxed);
            }
            self.kill().await;
        } else {
            self.set_health(new_health).await;
        }

        true
    }

    pub(super) async fn ignite_mob(&self, ticks: u16) {
        // Flame and Fire Aspect are applied after an accepted hit, even if it killed the mob.
        if ticks > 0
            && !self.entity.entity_type.fire_immune
            && self.death_time.load(std::sync::atomic::Ordering::Relaxed) == 0
        {
            self.burning
                .fetch_max(ticks, std::sync::atomic::Ordering::Relaxed);
            self.entity.set_on_fire(true).await;
        }
    }
    pub async fn add_effect(&self, effect: Effect) {
        let boost = effect.r#type == EffectType::HealthBoost;
        if self.try_add_effect(effect).await && boost {
            self.sync_max_health().await;
        }
    }

    pub(crate) fn max_health(&self) -> f32 {
        (self.entity.entity_type.max_health.unwrap_or(20.) + self.health_bonus.load()).min(1024.)
    }

    pub(crate) async fn sync_max_health(&self) {
        use pumpkin_protocol::{client::play::tracking::CAttributes, codec::var_int::VarInt};
        self.entity
            .tracked_self(&CAttributes {
                id: self.entity.entity_id.into(),
                count: 1.into(),
                properties: &[(VarInt(18), f64::from(self.max_health()), VarInt(0))],
            })
            .await;
    }

    pub(crate) async fn try_add_effect(&self, effect: Effect) -> bool {
        let mut effects = self.active_effects.lock().await;
        if let Some(old) = effects.get(&effect.r#type)
            && (old.amplifier > effect.amplifier
                || (old.amplifier == effect.amplifier
                    && (old.duration < 0
                        || (effect.duration >= 0 && old.duration >= effect.duration))))
        {
            return false;
        }
        if effect.r#type == EffectType::HealthBoost {
            self.health_bonus
                .store(4. * (1. + f32::from(effect.amplifier)));
        }
        let visual = matches!(
            effect.r#type,
            EffectType::Invisibility | EffectType::Glowing
        );
        effects.insert(effect.r#type, effect);
        self.has_effects
            .store(true, std::sync::atomic::Ordering::Relaxed);
        drop(effects);
        if visual {
            self.sync_effect_flags().await;
        }
        true
    }

    pub(crate) async fn sync_effect_flags(&self) {
        use pumpkin_protocol::client::play::{MetaDataType, Metadata};
        use std::sync::atomic::Ordering::Relaxed;
        let effects = self.active_effects.lock().await;
        let flags = i8::from(effects.contains_key(&EffectType::Invisibility)) << 5
            | i8::from(effects.contains_key(&EffectType::Glowing)) << 6;
        let old = self.entity.effect_flags.swap(flags, Relaxed);
        drop(effects);
        if flags != old {
            self.entity
                .send_meta_data(&[Metadata::new(
                    0,
                    MetaDataType::Byte,
                    self.entity.visual_flags(),
                )])
                .await;
        }
    }

    pub async fn has_effect(&self, effect: EffectType) -> bool {
        if !self.has_effects.load(std::sync::atomic::Ordering::Relaxed) {
            return false;
        }
        let effects = self.active_effects.lock().await;
        effects.contains_key(&effect)
    }

    pub async fn get_effect(&self, effect: EffectType) -> Option<Effect> {
        if !self.has_effects.load(std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        let effects = self.active_effects.lock().await;
        effects.get(&effect).cloned()
    }

    /// A stronger hit during hurt immunity only deals the excess damage.
    pub(super) fn damage_after_cooldown(&self, amount: f32) -> Option<f32> {
        if !amount.is_finite() || amount <= 0.0 || self.health.load() <= 0.0 {
            return None;
        }
        let invuln = advanced_config().combat.hurt_invulnerability_ticks.max(0);
        let recent = invuln > 0
            && self
                .time_until_regen
                .load(std::sync::atomic::Ordering::Relaxed)
                > 10;
        let previous = if recent {
            self.last_damage_taken.load()
        } else {
            0.0
        };
        if amount <= previous {
            return None;
        }
        if !recent && invuln > 0 {
            self.time_until_regen
                .store(10 + invuln, std::sync::atomic::Ordering::Relaxed);
        }
        self.last_damage_taken.store(amount);
        Some(amount - previous)
    }

    // Caller has already applied mitigation and the hurt cooldown.
    pub(super) async fn apply_mitigated_damage(
        &self,
        amount: f32,
        damage_type: DamageType,
    ) -> bool {
        if !self
            .apply_damage(amount, damage_type, None, None, None)
            .await
        {
            return false;
        }
        if advanced_config().pvp.hurt_animation {
            self.entity
                .world
                .read()
                .await
                .broadcast_packet_all(&CHurtAnimation::new(
                    VarInt(self.entity.entity_id),
                    self.entity.yaw.load(),
                ))
                .await;
        }
        true
    }

    /// Kills the Entity
    ///
    /// This is similar to `kill` but Spawn Particles, Animation and plays death sound
    pub async fn kill(&self) {
        self.set_health(0.0).await;

        // Plays the death sound
        self.entity
            .world
            .read()
            .await
            .send_entity_status(
                &self.entity,
                EntityStatus::PlayDeathSoundOrAddProjectileHitParticles,
            )
            .await;
    }
}

#[async_trait]
impl EntityBase for LivingEntity {
    async fn tick(&self, server: &Server) {
        self.entity.tick(server).await;

        if self
            .time_until_regen
            .load(std::sync::atomic::Ordering::Relaxed)
            > 0
        {
            self.time_until_regen
                .fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        }
        if self.health.load() <= 0.0
            && self.entity.entity_type != pumpkin_data::entity::EntityType::PLAYER
        {
            let time = self
                .death_time
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if time >= 20 {
                // Spawn Death particles
                self.entity
                    .world
                    .read()
                    .await
                    .send_entity_status(&self.entity, EntityStatus::AddDeathParticles)
                    .await;
                self.entity.remove().await;
            }
        }
    }
    async fn damage(&self, amount: f32, damage_type: DamageType) -> bool {
        let Some(amount) = self
            .adjust_damage(amount, damage_type)
            .await
            .and_then(|a| self.damage_after_cooldown(a))
        else {
            return false;
        };
        self.apply_mitigated_damage(amount, damage_type).await
    }
    fn get_entity(&self) -> &Entity {
        &self.entity
    }

    fn get_living_entity(&self) -> Option<&LivingEntity> {
        Some(self)
    }
}

#[async_trait]
impl NBTStorage for LivingEntity {
    async fn write_nbt(&self, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        self.entity.write_nbt(nbt).await;
        nbt.put("Health", NbtTag::Float(self.health.load()));
        // todo more...
    }

    async fn read_nbt(&mut self, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        self.entity.read_nbt(nbt).await;
        self.health.store(nbt.get_float("Health").unwrap_or(0.0));
        // todo more...
    }
}
