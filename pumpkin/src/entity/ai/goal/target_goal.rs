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

use pumpkin_data::{
    entity::{EffectType, EntityType},
    sound::Sound,
};
use pumpkin_protocol::client::play::{EquipmentSlot, MetaDataType, Metadata};
use pumpkin_protocol::codec::var_int::VarInt;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

#[derive(Default)]
struct Focus {
    id: Option<uuid::Uuid>,
    lost: u8,
    ticks: u32,
    last_seen: Option<Vector3<f64>>,
}

pub struct TargetGoal {
    focus: tokio::sync::Mutex<Focus>,
    cooldown: AtomicU8,
    range: f64,
}

impl TargetGoal {
    pub fn range_for(name: &str) -> Option<f64> {
        Some(match name {
            "ender_dragon" => 128.,
            "wither" => 70.,
            "enderman" | "ghast" => 64.,
            "zombie" | "husk" | "zombie_villager" | "drowned" => 35.,
            "skeleton" | "stray" | "bogged" | "pillager" | "vindicator" | "ravager"
            | "piglin_brute" | "blaze" | "warden" => 32.,
            "creeper" | "spider" | "cave_spider" | "wither_skeleton" | "silverfish"
            | "endermite" | "zoglin" | "hoglin" | "vex" | "phantom" | "guardian"
            | "elder_guardian" | "slime" | "magma_cube" => 16.,
            _ => return None,
        })
    }
    #[must_use]
    pub fn new(range: f64) -> Self {
        Self {
            focus: Default::default(),
            cooldown: AtomicU8::new(0),
            range,
        }
    }
}

fn world_difficulty(world: &World) -> Difficulty {
    match world.difficulty.load(Relaxed) {
        0 => Difficulty::Peaceful,
        1 => Difficulty::Easy,
        2 => Difficulty::Normal,
        _ => Difficulty::Hard,
    }
}

fn scaled_damage(base: f32, difficulty: &Difficulty) -> f32 {
    match difficulty {
        Difficulty::Peaceful => 0.0,
        Difficulty::Easy => (base * 0.5 + 1.).min(base),
        Difficulty::Normal => base,
        Difficulty::Hard => base * 1.5,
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
    // Traverse only voxels crossed by the sight line. Include fences below each voxel.
    let d = b.sub(&a);
    let mut cell = [a.x.floor() as i32, a.y.floor() as i32, a.z.floor() as i32];
    let mut step = [0; 3];
    let mut edge = [f64::INFINITY; 3];
    let mut interval = edge;
    for (i, (start, delta)) in [(a.x, d.x), (a.y, d.y), (a.z, d.z)].into_iter().enumerate() {
        if delta.abs() < 1e-10 {
            continue;
        }
        step[i] = if delta > 0. { 1 } else { -1 };
        edge[i] = (f64::from(cell[i] + step[i].max(0)) - start) / delta;
        interval[i] = 1. / delta.abs();
    }
    loop {
        for y in [cell[1], cell[1] - 1] {
            if y < -64 {
                continue;
            }
            let pos = BlockPos::new(cell[0], y, cell[2]);
            let Some(state) = crate::entity::ai::path::loaded_state(world, pos).await else {
                return false;
            };
            if state == 0 {
                continue;
            }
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
        let mut axis = 0;
        for i in 1..3 {
            if edge[i] < edge[axis] {
                axis = i;
            }
        }
        if edge[axis] > 1. {
            break;
        }
        cell[axis] += step[axis];
        edge[axis] += interval[axis];
    }
    true
}

#[async_trait]
impl Goal for TargetGoal {
    async fn can_start(&self, mob: &MobEntity) -> bool {
        let world = mob.get_entity().world.read().await.clone();
        world_difficulty(&world) != Difficulty::Peaceful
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
        let diff = world_difficulty(&world);
        let name = attacker.entity_type.resource_name;
        let ai_cfg = &pumpkin_config::advanced_config().mob_ai;
        if !ai_cfg.boss_ai_enabled && matches!(name, "ender_dragon" | "wither" | "warden") {
            return;
        }
        let ranged = matches!(
            name,
            "skeleton" | "stray" | "bogged" | "pillager" | "blaze" | "ghast" | "wither"
        );
        let mut focus = self.focus.lock().await;
        if focus.ticks == 0 && matches!(name, "skeleton" | "stray" | "bogged" | "pillager") {
            use pumpkin_data::item::Item;
            mob.living_entity
                .send_equipment_changes(&[(
                    EquipmentSlot::MainHand,
                    pumpkin_world::item::ItemStack::new(
                        1,
                        if name == "pillager" {
                            Item::CROSSBOW
                        } else {
                            Item::BOW
                        },
                    ),
                )])
                .await;
        }
        focus.ticks = focus.ticks.wrapping_add(1);
        if focus.id.is_none() && focus.ticks % 10 != 1 && mob.fuse.load(Relaxed) == 0 {
            return;
        }
        let mut candidates: Vec<_> = world
            .get_nearby_players(pos, self.range)
            .await
            .into_values()
            .filter(|p| eligible(p))
            .collect();
        candidates.sort_by(|a, b| {
            pos.squared_distance_to_vec(a.position())
                .total_cmp(&pos.squared_distance_to_vec(b.position()))
        });
        let eye = pos.add_raw(0., f64::from(attacker.standing_eye_height), 0.);
        let mut selected = None;
        for p in candidates {
            let tracking = focus.id == Some(p.gameprofile.id);
            if focus.id.is_some() && !tracking || p.abilities.lock().await.invulnerable {
                continue;
            }
            let dest = p.position();
            let dist = pos.squared_distance_to_vec(dest);
            let check = !tracking
                || dist < 9.
                || name == "creeper"
                || ranged && wait <= 1
                || focus.ticks % 5 == 0;
            let seen = if check {
                visible(
                    &world,
                    eye,
                    dest.add_raw(0., f64::from(p.get_entity().standing_eye_height), 0.),
                )
                .await
            } else {
                focus.lost == 0
            };
            if !seen && (!tracking || focus.lost >= 60) {
                continue;
            }
            if seen {
                focus.last_seen = Some(dest);
                focus.lost = 0;
            } else {
                focus.lost += 1;
            }
            if !tracking && ranged {
                self.cooldown.store(20, Relaxed);
            }
            focus.id = Some(p.gameprofile.id);
            selected = Some((p, dist, seen));
            break;
        }
        if name == "creeper" {
            let fuse = mob.fuse.load(Relaxed);
            let prime = selected
                .as_ref()
                .is_some_and(|(_, d, seen)| *seen && *d < if fuse > 0 { 49. } else { 9. });
            if prime && fuse == 0 {
                attacker.play_sound(Sound::EntityCreeperPrimed).await;
            }
            if prime || fuse > 0 {
                let next = if prime { fuse + 1 } else { fuse - 1 };
                mob.fuse.store(next, Relaxed);
                if next == 1 || next == 0 || next == 2 || !prime {
                    attacker
                        .send_meta_data(&[Metadata::new(
                            16,
                            MetaDataType::Integer,
                            VarInt(if prime { 1 } else { -1 }),
                        )])
                        .await;
                }
                if prime {
                    mob.navigator.lock().await.cancel();
                    return;
                }
            }
        }
        let Some((target, dist, seen)) = selected else {
            focus.id = None;
            focus.lost = 0;
            focus.last_seen = None;
            return;
        };
        let dest = focus.last_seen.unwrap_or(pos);
        let victim = target.get_entity();
        if focus.ticks % 4 == 1 {
            attacker
                .look_at(dest.add_raw(
                    0.,
                    f64::from(victim.standing_eye_height) - f64::from(attacker.standing_eye_height),
                    0.,
                ))
                .await;
        }
        let mut navigator = mob.navigator.lock().await;
        navigator.cancel();
        let speed = match name {
            "ender_dragon" => 0.55,
            "wither" => 0.35,
            "warden" => 0.32,
            "enderman" => 0.31,
            "spider" | "cave_spider" => 0.29,
            "vindicator" | "endermite" | "piglin_brute" => 0.3,
            "creeper" => 0.25,
            "zombie" | "husk" | "drowned" | "zombie_villager" => 0.23,
            "skeleton" | "stray" | "bogged" => 0.25,
            "ghast" | "blaze" => 0.24,
            _ => 0.23,
        };
        // Boss & flying altitude/orbital movement targets
        if name == "ender_dragon" {
            let swoop = focus.ticks % 120 < 35;
            let goal_pos = if swoop {
                dest.add_raw(0.0, 1.5, 0.0)
            } else {
                let angle = f64::from(focus.ticks) * 0.045;
                dest.add_raw(angle.cos() * 18.0, 8.0, angle.sin() * 18.0)
            };
            navigator.set_progress(NavigatorGoal {
                current_progress: pos,
                destination: goal_pos,
                speed,
            });
        } else if name == "ghast" {
            navigator.set_progress(NavigatorGoal {
                current_progress: pos,
                destination: dest.add_raw(0.0, 8.0, 0.0),
                speed,
            });
        } else if name == "wither" {
            navigator.set_progress(NavigatorGoal {
                current_progress: pos,
                destination: dest.add_raw(0.0, 5.0, 0.0),
                speed,
            });
        } else if name == "blaze" {
            navigator.set_progress(NavigatorGoal {
                current_progress: pos,
                destination: dest.add_raw(0.0, 3.0, 0.0),
                speed,
            });
        } else if !seen || !ranged || dist > 225. {
            navigator.set_progress(NavigatorGoal {
                current_progress: pos,
                destination: dest,
                speed,
            });
        } else if dist < 36. {
            navigator.set_progress(NavigatorGoal {
                current_progress: pos,
                destination: pos.add(&pos.sub(&dest)),
                speed: 0.14,
            });
        } else if ai_cfg.skeleton_strafing && matches!(name, "skeleton" | "stray" | "bogged") {
            // Skeleton strafing around target at optimal bow range.
            let dir = dest.sub(&pos);
            let sign = if (focus.ticks / 40) % 2 == 0 {
                1.0
            } else {
                -1.0
            };
            let strafe = Vector3::new(-dir.z * sign, 0.0, dir.x * sign);
            navigator.set_progress(NavigatorGoal {
                current_progress: pos,
                destination: pos.add(&strafe),
                speed: 0.16,
            });
        }
        drop(navigator);

        // Enderman teleportation (water avoidance & combat flank)
        if ai_cfg.enderman_teleport && name == "enderman" {
            let in_water = world
                .get_block(&attacker.block_pos.load())
                .await
                .is_ok_and(|b| b.name == "water");
            if in_water || (focus.ticks % 70 == 0 && dist > 16.0) {
                teleport_enderman(&world, attacker, dest).await;
            }
        }

        // Spider leaping pounce
        if ai_cfg.spider_climbing_and_leap
            && matches!(name, "spider" | "cave_spider")
            && seen
            && dist > 4.0
            && dist < 36.0
            && attacker.on_ground.load(Relaxed)
            && focus.ticks % 35 == 0
        {
            let d = dest.sub(&pos);
            let horiz = d.x.hypot(d.z).max(0.01);
            attacker
                .set_velocity(Vector3::new(d.x / horiz * 0.45, 0.42, d.z / horiz * 0.45))
                .await;
        }

        // Warden Darkness pulse & Sonic Boom (penetrates walls!)
        if ai_cfg.warden_sonic_boom && name == "warden" {
            if focus.ticks % 120 == 1 {
                for nearby in world.get_nearby_players(pos, 20.0).await.into_values() {
                    if eligible(&nearby) {
                        nearby
                            .receive_effect(EffectType::Darkness, 260, 0, 1.0)
                            .await;
                    }
                }
            }
            if dist > 16.0 && dist <= 225.0 && self.cooldown.load(Relaxed) <= 1 && eligible(&target)
            {
                self.cooldown.store(60, Relaxed);
                attacker.play_sound(Sound::EntityWardenSonicBoom).await;
                if target
                    .damage(scaled_damage(10.0, &diff), DamageType::SONIC_BOOM)
                    .await
                    && target.living_entity.health.load() > 0.0
                {
                    let saved = victim.velocity.load();
                    victim.knockback(1.2, pos.x - dest.x, pos.z - dest.z);
                    let velocity = victim.velocity.swap(saved);
                    world
                        .broadcast_packet_all(&CEntityVelocity::new(
                            victim.entity_id.into(),
                            velocity,
                        ))
                        .await;
                }
                return;
            }
        }

        // Wither passive regeneration
        if name == "wither" && focus.ticks % 20 == 0 {
            let max_hp = attacker.entity_type.max_health.unwrap_or(300.0);
            let hp = mob.living_entity.health.load();
            if hp > 0.0 && hp < max_hp {
                mob.living_entity.set_health((hp + 1.0).min(max_hp)).await;
            }
        }

        if !seen || self.cooldown.load(Relaxed) > 1 || !eligible(&target) || name == "creeper" {
            return;
        }
        if name == "ender_dragon" && dist > 36.0 && dist <= 1600.0 {
            self.cooldown.store(70, Relaxed);
            shoot(mob, eye, dest, &diff).await;
            return;
        }
        if ranged {
            let max_ranged_sq = match name {
                "ghast" | "wither" => 3600.0,
                _ => 225.0,
            };
            if dist <= max_ranged_sq {
                self.cooldown.store(
                    match name {
                        "pillager" => 50,
                        "ghast" => 60,
                        "wither" => 30,
                        "blaze" => 55,
                        _ if diff == Difficulty::Hard => 20,
                        _ => 40,
                    },
                    Relaxed,
                );
                if name == "blaze" {
                    for _ in 0..ai_cfg.blaze_volley_count {
                        shoot(mob, eye, dest, &diff).await;
                    }
                } else {
                    shoot(mob, eye, dest, &diff).await;
                }
            }
            return;
        }
        let width = f64::from(attacker.bounding_box_size.load().width);
        let reach = 1.1 + width * 0.5 + f64::from(victim.bounding_box_size.load().width) * 0.5;
        if dist > reach * reach {
            return;
        }
        self.cooldown.store(20, Relaxed);
        let base = match name {
            "warden" => 30.,
            "ender_dragon" => 10.,
            "enderman" => 7.,
            "spider" | "cave_spider" | "silverfish" | "endermite" | "phantom" => 2.,
            "wither_skeleton" => 8.,
            "ravager" => 12.,
            "hoglin" | "zoglin" | "vex" | "guardian" => 6.,
            "vindicator" | "piglin_brute" => 13.,
            "elder_guardian" => 8.,
            "slime" | "magma_cube" => 4.,
            _ => 3.,
        };
        world
            .broadcast_packet_all(&CEntityAnimation::new(
                attacker.entity_id.into(),
                Animation::SwingMainArm as u8,
            ))
            .await;
        if target
            .damage(scaled_damage(base, &diff), DamageType::MOB_ATTACK)
            .await
            && target.living_entity.health.load() > 0.0
        {
            match name {
                "cave_spider" => {
                    target.receive_effect(EffectType::Poison, 140, 0, 1.0).await;
                }
                "wither_skeleton" => {
                    target.receive_effect(EffectType::Wither, 200, 0, 1.0).await;
                }
                "husk" => {
                    target.receive_effect(EffectType::Hunger, 140, 0, 1.0).await;
                }
                _ => {}
            }
            let saved = victim.velocity.load();
            let kb = if matches!(name, "ender_dragon" | "warden" | "ravager") {
                1.0
            } else {
                0.4
            };
            victim.knockback(kb, pos.x - dest.x, pos.z - dest.z);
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
        assert_eq!(scaled_damage(3., &Difficulty::Peaceful), 0.);
        assert_eq!(scaled_damage(3., &Difficulty::Normal), 3.);
    }
}

async fn teleport_enderman(world: &World, attacker: &crate::entity::Entity, around: Vector3<f64>) {
    for _ in 0..8 {
        let tx = around.x + (rand::random::<f64>() - 0.5) * 16.0;
        let tz = around.z + (rand::random::<f64>() - 0.5) * 16.0;
        let base_y = around.y.floor() as i32;
        for dy in [0, 1, -1, 2, -2] {
            let p = BlockPos::new(tx.floor() as i32, base_y + dy, tz.floor() as i32);
            let (Some(below), Some(feet), Some(head), Some(top)) = (
                crate::entity::ai::path::loaded_state(world, p.down()).await,
                crate::entity::ai::path::loaded_state(world, p).await,
                crate::entity::ai::path::loaded_state(world, p.up()).await,
                crate::entity::ai::path::loaded_state(world, p.offset(Vector3::new(0, 2, 0))).await,
            ) else {
                continue;
            };
            if below != 0
                && !get_block_collision_shapes(below)
                    .unwrap_or_default()
                    .is_empty()
                && feet == 0
                && head == 0
                && top == 0
            {
                attacker.play_sound(Sound::EntityEndermanTeleport).await;
                attacker
                    .teleport(
                        Vector3::new(
                            f64::from(p.0.x) + 0.5,
                            f64::from(p.0.y),
                            f64::from(p.0.z) + 0.5,
                        ),
                        attacker.yaw.load(),
                        attacker.pitch.load(),
                    )
                    .await;
                attacker.play_sound(Sound::EntityEndermanTeleport).await;
                return;
            }
        }
    }
}

async fn shoot(mob: &MobEntity, eye: Vector3<f64>, target: Vector3<f64>, diff: &Difficulty) {
    let e = mob.get_entity();
    let world = e.world.read().await.clone();
    let (proj_type, speed, damage, sound, gravity_arc) = match e.entity_type {
        EntityType::BLAZE => (
            EntityType::SMALL_FIREBALL,
            1.0,
            5.0,
            Sound::EntityBlazeShoot,
            false,
        ),
        EntityType::GHAST => (
            EntityType::FIREBALL,
            1.0,
            6.0,
            Sound::EntityGhastShoot,
            false,
        ),
        EntityType::WITHER => (
            EntityType::WITHER_SKULL,
            1.1,
            8.0,
            Sound::EntityWitherShoot,
            false,
        ),
        EntityType::ENDER_DRAGON => (
            EntityType::DRAGON_FIREBALL,
            1.1,
            8.0,
            Sound::EntityEnderDragonShoot,
            false,
        ),
        _ => (EntityType::ARROW, 1.6, 4.0, Sound::EntityArrowShoot, true),
    };
    let start = eye.add_raw(0., -0.1, 0.);
    let mut aim = target.add_raw(0., 0.8, 0.).sub(&start);
    if gravity_arc {
        aim.y += 0.025 * (aim.x.hypot(aim.z) / speed).powi(2);
    }
    let scale = speed / aim.length().max(0.01);
    let spread = match diff {
        Difficulty::Hard => 0.03,
        Difficulty::Normal => 0.07,
        _ => 0.11,
    };
    let jitter = || (rand::random::<f64>() - rand::random::<f64>()) * spread;
    let v = aim
        .multiply(scale, scale, scale)
        .add_raw(jitter(), jitter(), jitter());
    let entity = world.create_entity(start, proj_type);
    entity
        .spawn_data
        .store(e.entity_id + i32::from(gravity_arc), Relaxed);
    entity.velocity.store(v);
    entity.set_rotation(
        v.x.atan2(v.z).to_degrees() as f32,
        v.y.atan2(v.x.hypot(v.z)).to_degrees() as f32,
    );
    world
        .spawn_entity(Arc::new(crate::entity::shots::Shot {
            entity,
            owner: e.entity_id,
            pickup: None,
            damage,
            age: Default::default(),
        }))
        .await;
    e.play_sound(sound).await;
}

pub(crate) async fn detonate(mob: &MobEntity, server: &crate::server::Server) {
    let e = mob.get_entity();
    let world = e.world.read().await.clone();
    let pos = e.pos.load();
    e.play_sound(Sound::EntityGenericExplode).await;
    e.remove().await;
    for p in world.get_nearby_players(pos, 6.).await.into_values() {
        if eligible(&p)
            && visible(
                &world,
                pos.add_raw(0., 0.5, 0.),
                p.position().add_raw(0., 1., 0.),
            )
            .await
        {
            let exposure = 1. - (pos.squared_distance_to_vec(p.position()).sqrt() / 6.) as f32;
            let damage = (21. * (exposure * exposure + exposure) + 1.).floor();
            p.damage(
                scaled_damage(damage, &BASIC_CONFIG.default_difficulty),
                DamageType::EXPLOSION,
            )
            .await;
        }
    }
    // The block explosion routine assumes all sampled heights are in bounds.
    if world
        .get_block_state(&e.block_pos.load().offset(Vector3::new(0, -7, 0)))
        .await
        .is_ok()
        && world
            .get_block_state(&e.block_pos.load().offset(Vector3::new(0, 7, 0)))
            .await
            .is_ok()
    {
        world.explode(server, pos, 3.).await;
    }
}
