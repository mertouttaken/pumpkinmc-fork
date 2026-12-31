use std::sync::{Arc, atomic::AtomicU32};

use async_trait::async_trait;
use pumpkin_data::{damage::DamageType, entity::EntityType};
use pumpkin_util::math::vector3::Vector3;

use crate::{server::Server, world::World};

use super::{Entity, EntityBase, living::LivingEntity, player::Player};

pub struct ExperienceOrbEntity {
    entity: Entity,
    physics: tokio::sync::Mutex<super::ai::path::Navigator>,
    amount: AtomicU32,
    orb_age: AtomicU32,
}

impl ExperienceOrbEntity {
    pub(crate) fn absorb(&self, other: &Self) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        let n = other.amount.load(Relaxed);
        let mut old = self.amount.load(Relaxed);
        while old > 0 && old.saturating_add(n) <= 32767 {
            match self
                .amount
                .compare_exchange_weak(old, old + n, Relaxed, Relaxed)
            {
                Ok(_) => {
                    self.orb_age.store(0, Relaxed);
                    return true;
                }
                Err(now) => old = now,
            }
        }
        false
    }

    pub fn new(entity: Entity, amount: u32) -> Self {
        entity.yaw.store(rand::random::<f32>() * 360.0);
        Self {
            entity,
            physics: Default::default(),
            amount: AtomicU32::new(amount),
            orb_age: AtomicU32::new(0),
        }
    }

    pub async fn spawn(world: &Arc<World>, position: Vector3<f64>, amount: u32) {
        let mult = pumpkin_config::advanced_config()
            .gameplay
            .xp_drop_multiplier;
        let mut amount = if (mult - 1.0).abs() <= f64::EPSILON {
            amount
        } else if mult <= 0.0 || !mult.is_finite() {
            0
        } else {
            ((f64::from(amount) * mult)
                .round()
                .clamp(0.0, f64::from(u32::MAX))) as u32
        };
        while amount > 0 {
            let i = Self::round_to_orb_size(amount);
            amount -= i;
            let entity = world.create_entity(position, EntityType::EXPERIENCE_ORB);
            let orb = Arc::new(Self::new(entity, i));
            world.spawn_entity(orb).await;
        }
    }

    fn round_to_orb_size(value: u32) -> u32 {
        if value >= 2477 {
            2477
        } else if value >= 1237 {
            1237
        } else if value >= 617 {
            617
        } else if value >= 307 {
            307
        } else if value >= 149 {
            149
        } else if value >= 73 {
            73
        } else if value >= 37 {
            37
        } else if value >= 17 {
            17
        } else if value >= 7 {
            7
        } else if value >= 3 {
            3
        } else {
            1
        }
    }
}

#[async_trait]
impl EntityBase for ExperienceOrbEntity {
    fn exp_orb(&self) -> Option<&Self> {
        Some(self)
    }
    fn orb_packet(&self) -> Option<pumpkin_protocol::client::play::CSpawnExperienceOrb> {
        Some(pumpkin_protocol::client::play::CSpawnExperienceOrb {
            entity_id: self.entity.entity_id.into(),
            position: self.entity.pos.load(),
            value: self.amount.load(std::sync::atomic::Ordering::Relaxed) as i16,
        })
    }

    async fn tick(&self, _server: &Server) {
        let pos = self.entity.pos.load();
        let world = self.entity.world.read().await.clone();
        if let Some(player) = world.get_closest_player(pos, 8.0).await
            && player.gamemode.load() != pumpkin_util::GameMode::Spectator
            && player.living_entity.health.load() > 0.0
        {
            let mut delta = player.position().sub(&pos);
            delta.y += f64::from(player.living_entity.entity.standing_eye_height) * 0.5;
            let distance = delta.length();
            if (0.01..8.0).contains(&distance) {
                let pull = (1.0 - distance / 8.0).powi(2) * 0.1 / distance;
                self.entity.velocity.store(Vector3::new(
                    delta.x * pull,
                    delta.y * pull,
                    delta.z * pull,
                ));
            }
        }
        self.physics
            .lock()
            .await
            .move_body(&self.entity, 0.03, false)
            .await;

        let age = self
            .orb_age
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if age >= 6000 {
            self.entity.remove().await;
        }
    }

    fn get_entity(&self) -> &Entity {
        &self.entity
    }

    async fn on_player_collision(&self, player: Arc<Player>) {
        if player.gamemode.load() == pumpkin_util::GameMode::Spectator
            || player.living_entity.health.load() <= 0.0
        {
            return;
        }
        if player
            .experience_pick_up_delay
            .compare_exchange(
                0,
                2,
                std::sync::atomic::Ordering::AcqRel,
                std::sync::atomic::Ordering::Relaxed,
            )
            .is_ok()
        {
            let raw_xp = self.amount.swap(0, std::sync::atomic::Ordering::Relaxed) as i32;
            if raw_xp <= 0 {
                player
                    .experience_pick_up_delay
                    .store(0, std::sync::atomic::Ordering::Relaxed);
                return;
            }
            player.living_entity.pickup(&self.entity, 1).await;
            let remaining_xp = player.apply_mending(raw_xp).await;
            if remaining_xp > 0 {
                player.add_experience_points(remaining_xp).await;
            }
            // TODO: pickingCount for merging
            self.entity.remove().await;
        }
    }

    async fn damage(&self, _amount: f32, _damage_type: DamageType) -> bool {
        false
    }

    fn get_living_entity(&self) -> Option<&LivingEntity> {
        None
    }
}
