use pumpkin_data::{
    particle::Particle,
    sound::{Sound, SoundCategory},
};
use pumpkin_protocol::{client::play::CEntityVelocity, codec::var_int::VarInt};
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::item::ItemStack;

use crate::{
    entity::{Entity, player::Player},
    world::World,
};

#[derive(Debug, Clone, Copy)]
pub enum AttackType {
    Knockback,
    Critical,
    Sweeping,
    Strong,
    Weak,
}

impl AttackType {
    pub async fn new(player: &Player, attack_cooldown_progress: f32) -> Self {
        let entity = &player.living_entity.entity;

        let sprinting = entity.sprinting.load(std::sync::atomic::Ordering::Relaxed);
        let on_ground = entity.on_ground.load(std::sync::atomic::Ordering::Relaxed);
        let sword = player
            .inventory()
            .lock()
            .await
            .held_item()
            .is_some_and(ItemStack::is_sword);

        let is_strong = attack_cooldown_progress > 0.9;
        if sprinting && is_strong {
            return Self::Knockback;
        }

        // Vanilla 1.21.4 critical hit: falling (fall_distance > 0), not on ground,
        // not sprinting, not riding, and not affected by Blindness.
        if is_strong
            && !on_ground
            && player.living_entity.fall_distance.load() > 0.0
            && player.riding.load(std::sync::atomic::Ordering::Relaxed) == 0
            && !player
                .living_entity
                .has_effect(pumpkin_data::entity::EffectType::Blindness)
                .await
        {
            let world = player.world().await;
            let at = entity.block_pos.load();
            if let Some(id) = super::ai::path::loaded_state(&world, at).await
                && let Some(block) = pumpkin_data::block::Block::from_state_id(id)
                && !crate::block::fixtures::contains_water(&block, id)
                && !matches!(
                    block.name,
                    "ladder"
                        | "vine"
                        | "scaffolding"
                        | "weeping_vines"
                        | "weeping_vines_plant"
                        | "twisting_vines"
                        | "twisting_vines_plant"
                        | "cave_vines"
                        | "cave_vines_plant"
                )
            {
                return Self::Critical;
            }
        }

        if sword
            && on_ground
            && player.riding.load(std::sync::atomic::Ordering::Relaxed) == 0
            && is_strong
            && !player
                .survival
                .fast_moving
                .load(std::sync::atomic::Ordering::Relaxed)
        {
            return Self::Sweeping;
        }

        if is_strong { Self::Strong } else { Self::Weak }
    }
}

pub async fn handle_knockback(attacker: &Entity, world: &World, victim: &Entity, strength: f64) {
    let saved_velo = victim.velocity.load();
    if super::mob::walks(victim.entity_type) {
        let from = attacker.pos.load();
        let to = victim.pos.load();
        // Sprint and Knockback add a second impulse after halving the initial push.
        let push = if strength > 1.0 {
            0.2 + 0.5 * (strength - 1.0)
        } else {
            0.4
        };
        victim.knockback(push, from.x - to.x, from.z - to.z);
    } else {
        let yaw = attacker.yaw.load().to_radians();
        victim.knockback(strength * 0.5, f64::from(yaw.sin()), -f64::from(yaw.cos()));
    }

    let entity_id = VarInt(victim.entity_id);
    let victim_velocity = victim.velocity.load();

    let packet = CEntityVelocity::new(entity_id, victim_velocity);
    // Slow the attacker once for the primary hit, regardless of sweep target count.
    if strength >= 1. {
        let velocity = attacker.velocity.load();
        attacker.velocity.store(velocity.multiply(0.6, 1.0, 0.6));
    }

    // Server-simulated mobs must consume the impulse on their next tick.
    if !super::mob::walks(victim.entity_type) {
        victim.velocity.store(saved_velo);
    }
    world.broadcast_packet_all(&packet).await;
}

pub async fn spawn_sweep_particle(attacker_entity: &Entity, world: &World, pos: &Vector3<f64>) {
    let yaw = attacker_entity.yaw.load();
    let d = -f64::from((yaw.to_radians()).sin());
    let e = f64::from((yaw.to_radians()).cos());

    let scale = 0.5;
    let body_y = pos.y + f64::from(attacker_entity.height()) * scale;

    world
        .spawn_particle(
            Vector3::new(pos.x + d, body_y, pos.z + e),
            Vector3::new(0.0, 0.0, 0.0),
            0.0,
            0,
            Particle::SweepAttack,
        )
        .await;
}

pub async fn player_attack_sound(pos: &Vector3<f64>, world: &World, attack_type: AttackType) {
    match attack_type {
        AttackType::Knockback => {
            world
                .play_sound(
                    Sound::EntityPlayerAttackKnockback,
                    SoundCategory::Players,
                    pos,
                )
                .await;
        }
        AttackType::Critical => {
            world
                .play_sound(Sound::EntityPlayerAttackCrit, SoundCategory::Players, pos)
                .await;
        }
        AttackType::Sweeping => {
            world
                .play_sound(Sound::EntityPlayerAttackSweep, SoundCategory::Players, pos)
                .await;
        }
        AttackType::Strong => {
            world
                .play_sound(Sound::EntityPlayerAttackStrong, SoundCategory::Players, pos)
                .await;
        }
        AttackType::Weak => {
            world
                .play_sound(Sound::EntityPlayerAttackWeak, SoundCategory::Players, pos)
                .await;
        }
    };
}
