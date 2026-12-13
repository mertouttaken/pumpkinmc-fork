use std::sync::Arc;

use async_trait::async_trait;
use pumpkin_data::entity::EntityType;
use pumpkin_util::math::vector3::Vector3;
use tokio::sync::Mutex;
use zombie::Zombie;

use crate::{server::Server, world::World};

use super::{
    Entity, EntityBase,
    ai::{goal::Goal, path::Navigator},
    living::LivingEntity,
};

mod drops;
pub mod zombie;

/// Only ground mobs use the walking solver. Flying and aquatic species need their own physics.
pub(crate) fn walks(kind: EntityType) -> bool {
    kind.max_health.is_some()
        && !matches!(
            kind.resource_name,
            "allay"
                | "axolotl"
                | "bat"
                | "bee"
                | "blaze"
                | "breeze"
                | "cod"
                | "dolphin"
                | "elder_guardian"
                | "ender_dragon"
                | "ghast"
                | "glow_squid"
                | "guardian"
                | "parrot"
                | "phantom"
                | "pufferfish"
                | "salmon"
                | "shulker"
                | "squid"
                | "tadpole"
                | "tropical_fish"
                | "vex"
                | "wither"
                | "player"
        )
}

#[test]
fn ground_physics_excludes_fliers_fish_and_players() {
    for kind in [
        EntityType::ZOMBIE,
        EntityType::COW,
        EntityType::SKELETON,
        EntityType::PIG,
    ] {
        assert!(walks(kind));
    }
    for kind in [EntityType::BAT, EntityType::COD, EntityType::PLAYER] {
        assert!(!walks(kind));
    }
}

pub struct MobEntity {
    pub living_entity: LivingEntity,
    pub goals: Mutex<Vec<(Arc<dyn Goal>, bool)>>,
    pub navigator: Mutex<Navigator>,
}

#[async_trait]
impl EntityBase for MobEntity {
    async fn tick(&self, server: &Server) {
        self.living_entity.tick(server).await;
        use std::sync::atomic::Ordering::Relaxed;
        let living = &self.living_entity;
        if living.health.load() <= 0.0 {
            // LivingEntity increments death_time once per tick until removal.
            if living.death_time.load(Relaxed) == 1 {
                drops::spawn(&living.entity, living.player_hit_ticks.load(Relaxed) > 0).await;
            }
            return;
        }
        {
            let mut effects = living.active_effects.lock().await;
            let mut change = 0.;
            effects.retain(|kind, e| {
                use pumpkin_data::entity::EffectType::*;
                match kind {
                    Poison
                        if e.duration % (25 >> e.amplifier.min(4)) == 0
                            && living.health.load() > 1. =>
                    {
                        change -= 1.
                    }
                    Regeneration if e.duration % (50 >> e.amplifier.min(5)) == 0 => change += 1.,
                    _ => {}
                }
                if e.duration > 0 {
                    e.duration -= 1;
                }
                e.duration != 0
            });
            drop(effects);
            if change != 0. {
                living
                    .set_health(
                        (living.health.load() + change)
                            .clamp(1., living.entity.entity_type.max_health.unwrap_or(20.)),
                    )
                    .await;
            }
        }
        if living.player_hit_ticks.load(Relaxed) > 0 {
            living.player_hit_ticks.fetch_sub(1, Relaxed);
        }
        let mut goals = self.goals.lock().await;
        for (goal, running) in goals.iter_mut() {
            if *running {
                if goal.should_continue(self).await {
                    goal.tick(self).await;
                } else {
                    *running = false;
                }
            } else {
                *running = goal.can_start(self).await;
            }
        }
        let mut navigator = self.navigator.lock().await;
        navigator.tick(&self.living_entity).await;
    }

    fn get_entity(&self) -> &Entity {
        &self.living_entity.entity
    }

    fn get_living_entity(&self) -> Option<&LivingEntity> {
        Some(&self.living_entity)
    }
}

pub async fn from_type(
    entity_type: EntityType,
    position: Vector3<f64>,
    world: &Arc<World>,
) -> Arc<dyn EntityBase> {
    let entity = world.create_entity(position, entity_type);
    let mob = MobEntity {
        living_entity: LivingEntity::new(entity),
        goals: Mutex::new(vec![]),
        navigator: Mutex::new(Navigator::default()),
    };
    match entity_type {
        EntityType::ZOMBIE
        | EntityType::HUSK
        | EntityType::ZOMBIE_VILLAGER
        | EntityType::DROWNED => Zombie::make(&mob).await,
        // TODO
        _ => (),
    }
    Arc::new(mob)
}

impl MobEntity {
    pub async fn goal<T: Goal + 'static>(&self, goal: T) {
        self.goals.lock().await.push((Arc::new(goal), false));
    }
}
