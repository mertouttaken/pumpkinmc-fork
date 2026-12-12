use super::Goal;
use crate::{
    entity::{EntityBase, ai::path::NavigatorGoal, mob::MobEntity, player::Player},
    world::World,
};
use async_trait::async_trait;
use pumpkin_config::BASIC_CONFIG;
use pumpkin_data::damage::DamageType;
use pumpkin_protocol::client::play::{Animation, CEntityAnimation, CEntityVelocity};
use pumpkin_util::{
    Difficulty, GameMode,
    math::{boundingbox::BoundingBox, position::BlockPos, vector3::Vector3},
};
use pumpkin_world::block::registry::get_block_collision_shapes;
use std::sync::atomic::{AtomicU8, Ordering};

pub struct TargetGoal {
    cooldown: AtomicU8,
    range: f64,
}

impl TargetGoal {
    #[must_use]
    pub fn new(range: f64) -> Self {
        Self {
            cooldown: AtomicU8::new(0),
            range,
        }
    }
}

fn attack_damage(difficulty: &Difficulty) -> f32 {
    match difficulty {
        Difficulty::Peaceful => 0.0,
        Difficulty::Easy => 2.5,
        Difficulty::Normal => 3.0,
        Difficulty::Hard => 4.5,
    }
}

fn eligible(p: &Player) -> bool {
    p.has_client_loaded()
        && matches!(p.gamemode.load(), GameMode::Survival | GameMode::Adventure)
        && p.living_entity.health.load() > 0.0
        && !p
            .living_entity
            .entity
            .is_invulnerable_to(&DamageType::MOB_ATTACK)
}

// Clip the eye-to-eye segment against each collision box, including thin blocks.
fn intersects(a: Vector3<f64>, b: Vector3<f64>, bounds: &BoundingBox) -> bool {
    let (mut near, mut far) = (0.0_f64, 1.0_f64);
    for (start, end, min, max) in [
        (a.x, b.x, bounds.min.x, bounds.max.x),
        (a.y, b.y, bounds.min.y, bounds.max.y),
        (a.z, b.z, bounds.min.z, bounds.max.z),
    ] {
        let delta = end - start;
        if delta.abs() < 1e-10 {
            if start < min || start > max {
                return false;
            }
            continue;
        }
        let t = (min - start) / delta;
        let u = (max - start) / delta;
        near = near.max(t.min(u));
        far = far.min(t.max(u));
        if near > far {
            return false;
        }
    }
    true
}

async fn visible(world: &World, a: Vector3<f64>, b: Vector3<f64>) -> bool {
    for x in a.x.min(b.x).floor() as i32..=a.x.max(b.x).floor() as i32 {
        for z in a.z.min(b.z).floor() as i32..=a.z.max(b.z).floor() as i32 {
            for y in (a.y.min(b.y).floor() as i32 - 1).max(-64)..=a.y.max(b.y).floor() as i32 {
                let pos = BlockPos::new(x, y, z);
                let Ok(state) = world.get_block_state_id(&pos).await else {
                    return false;
                };
                let base = BoundingBox::from_block_raw(&pos);
                for shape in get_block_collision_shapes(state).unwrap_or_default() {
                    if intersects(
                        a,
                        b,
                        &base.offset(BoundingBox::new_array(shape.min, shape.max)),
                    ) {
                        return false;
                    }
                }
            }
        }
    }
    true
}

#[async_trait]
impl Goal for TargetGoal {
    async fn can_start(&self, _mob: &MobEntity) -> bool {
        BASIC_CONFIG.default_difficulty != Difficulty::Peaceful
    }
    async fn should_continue(&self, mob: &MobEntity) -> bool {
        self.can_start(mob).await
    }
    async fn tick(&self, mob: &MobEntity) {
        let wait = self.cooldown.load(Ordering::Relaxed);
        self.cooldown
            .store(wait.saturating_sub(1), Ordering::Relaxed);
        let attacker = mob.get_entity();
        let pos = attacker.pos.load();
        let world = attacker.world.read().await.clone();
        let Some(target) = world
            .get_nearby_players(pos, self.range)
            .await
            .into_values()
            .filter(|p| eligible(p))
            .min_by(|a, b| {
                pos.squared_distance_to_vec(a.position())
                    .total_cmp(&pos.squared_distance_to_vec(b.position()))
            })
        else {
            return;
        };
        if target.abilities.lock().await.invulnerable {
            return;
        }
        let dest = target.position();
        mob.navigator.lock().await.set_progress(NavigatorGoal {
            current_progress: pos,
            destination: dest,
            speed: 0.1,
        });
        if wait > 1 || pos.squared_distance_to_vec(dest) > 1.65 * 1.65 {
            return;
        }
        let victim = target.get_entity();
        let mut a = pos;
        let mut b = dest;
        a.y += f64::from(attacker.standing_eye_height);
        b.y += f64::from(victim.standing_eye_height);
        if !visible(&world, a, b).await || !eligible(&target) {
            return;
        }
        self.cooldown.store(20, Ordering::Relaxed);
        world
            .broadcast_packet_all(&CEntityAnimation::new(
                attacker.entity_id.into(),
                Animation::SwingMainArm as u8,
            ))
            .await;
        if target
            .damage(
                attack_damage(&BASIC_CONFIG.default_difficulty),
                DamageType::MOB_ATTACK,
            )
            .await
            && target.living_entity.health.load() > 0.0
        {
            let saved = victim.velocity.load();
            victim.knockback(0.4, pos.x - dest.x, pos.z - dest.z);
            let velocity = victim.velocity.swap(saved);
            world
                .broadcast_packet_all(&CEntityVelocity::new(victim.entity_id.into(), velocity))
                .await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wall_blocks_melee_but_slab_below_eyes_does_not() {
        let a = Vector3::new(-0.4, 1.7, 0.5);
        let b = Vector3::new(1.1, 1.6, 0.5);
        assert!(intersects(
            a,
            b,
            &BoundingBox::new_array([0., 1., 0.], [0.1, 2., 1.])
        ));
        assert!(!intersects(
            a,
            b,
            &BoundingBox::new_array([0., 0., 0.], [1., 0.5, 1.])
        ));
    }
    #[test]
    fn peaceful_disables_damage() {
        assert_eq!(attack_damage(&Difficulty::Peaceful), 0.);
        assert_eq!(attack_damage(&Difficulty::Normal), 3.);
    }
}
