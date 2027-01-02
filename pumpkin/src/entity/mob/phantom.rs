use super::MobEntity;
use crate::entity::{EntityBase, ai::path::resolve_loaded};
use pumpkin_data::damage::DamageType;
use pumpkin_util::{Difficulty, GameMode, math::vector3::Vector3};

impl MobEntity {
    pub(super) async fn phantom_tick(&self) {
        let living = &self.living_entity;
        let entity = &living.entity;
        let world = entity.world.read().await.clone();
        let difficulty = world.current_difficulty();
        if difficulty == Difficulty::Peaceful {
            entity.remove().await;
            return;
        }
        let pos = entity.pos.load();
        let (age, time) = {
            let time = world.level_time.lock().await;
            (time.world_age, time.time_of_day)
        };
        let phase = (age + i64::from(entity.entity_id) * 37).rem_euclid(240);
        if age % 20 == 0 && time.rem_euclid(24000) < 12000 && !world.weather.lock().await.raining {
            let at = entity.block_pos.load();
            if world
                .loaded_top_block(pumpkin_util::math::vector2::Vector2::new(at.0.x, at.0.z))
                .await
                .is_some_and(|y| y < at.0.y)
            {
                living.ignite_mob(160).await;
            }
        }
        let target = world
            .nearby_player_list(pos, 64.)
            .await
            .into_iter()
            .filter(|p| {
                matches!(p.gamemode.load(), GameMode::Survival | GameMode::Adventure)
                    && p.living_entity.health.load() > 0.
            })
            .min_by(|a, b| {
                pos.squared_distance_to_vec(a.position())
                    .total_cmp(&pos.squared_distance_to_vec(b.position()))
            });
        let Some(p) = target else { return };
        let angle = phase as f64 * 0.045 + f64::from(entity.entity_id);
        let dive = (110..185).contains(&phase);
        let goal = if dive {
            p.position().add_raw(0., 1., 0.)
        } else {
            p.position()
                .add_raw(angle.cos() * 9., 10. + angle.sin() * 2., angle.sin() * 9.)
        };
        let delta = goal.sub(&pos);
        let scale = (if dive { 0.55 } else { 0.32 }) / delta.length().max(1.);
        let v = Vector3::new(delta.x * scale, delta.y * scale, delta.z * scale);
        let Some((next, _, _)) = resolve_loaded(&world, entity, pos, v, false).await else {
            return;
        };
        let yaw = (-v.x.atan2(v.z)).to_degrees() as f32;
        let pitch = (-v.y.atan2(v.x.hypot(v.z))).to_degrees() as f32;
        entity.sync_motion(next, next.sub(&pos), yaw, pitch).await;
        if dive && phase % 20 == 0 && next.squared_distance_to_vec(goal) < 2.25 {
            let amount = super::super::ai::goal::target_goal::scaled_damage(6., &difficulty);
            p.damage(amount, DamageType::MOB_ATTACK).await;
        }
    }
}
