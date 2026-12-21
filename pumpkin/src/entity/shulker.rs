use super::{Entity, EntityBase, living::LivingEntity, mob::MobEntity, player::Player};
use crate::{server::Server, world::World};
use pumpkin_data::{
    damage::DamageType,
    entity::{EffectType, EntityType},
    sound::Sound,
};
use pumpkin_protocol::{
    client::play::{MetaDataType, Metadata},
    codec::var_int::VarInt,
};
use pumpkin_util::{
    Difficulty, GameMode,
    math::{position::BlockPos, vector3::Vector3},
};
use pumpkin_world::block::BlockDirection as D;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
};
#[derive(Default)]
pub struct Shell {
    pub open: AtomicBool,
    pub face: AtomicU32,
    clock: AtomicU32,
    cooldown: AtomicU32,
    pub escape: AtomicBool,
}
fn valid(p: &Player) -> bool {
    p.has_client_loaded()
        && matches!(p.gamemode.load(), GameMode::Adventure | GameMode::Survival)
        && p.living_entity.health.load() > 0.
}
async fn anchor(w: &World, p: BlockPos) -> Option<D> {
    if !w.get_block_state(&p).await.is_ok_and(|s| s.air) {
        return None;
    }
    for d in [D::Down, D::Up, D::North, D::South, D::East, D::West] {
        if w.get_block_state(&p.offset(d.to_offset()))
            .await
            .is_ok_and(|s| s.is_solid)
            && w.get_block_state(&p.offset(d.opposite().to_offset()))
                .await
                .is_ok_and(|s| s.collision_shapes.is_empty())
        {
            return Some(d);
        }
    }
    None
}
async fn clear(w: &World, from: Vector3<f64>, to: Vector3<f64>) -> bool {
    let delta = to.sub(&from);
    let steps = (delta.length() * 3.).ceil() as i32;
    for i in 1..steps {
        let p = from.add(&(delta * (i as f64 / steps as f64)));
        if !w
            .get_block_state(&BlockPos::floored(p.x, p.y, p.z))
            .await
            .is_ok_and(|s| s.collision_shapes.is_empty())
        {
            return false;
        }
    }
    true
}
impl MobEntity {
    async fn peek(&self, open: bool) {
        if self.shell.open.swap(open, Relaxed) == open {
            return;
        }
        let e = &self.living_entity.entity;
        e.send_meta_data(&[Metadata::new(
            17,
            MetaDataType::Byte,
            if open { 100i8 } else { 0 },
        )])
        .await;
        e.play_sound(if open {
            Sound::EntityShulkerOpen
        } else {
            Sound::EntityShulkerClose
        })
        .await;
    }
    pub async fn shulker_tick(&self) {
        let e = &self.living_entity.entity;
        let w = e.world.read().await.clone();
        let sh = &self.shell;
        if sh.clock.fetch_add(1, Relaxed) % 5 != 0 {
            return;
        }
        let pos = e.block_pos.load();
        let mut face = anchor(&w, pos).await;
        if face.is_none() || sh.escape.swap(false, Relaxed) {
            for _ in 0..8 {
                let offset = || i32::from(rand::random::<u8>() % 17) - 8;
                let dest =
                    BlockPos::new(pos.0.x + offset(), pos.0.y + offset(), pos.0.z + offset());
                if !(-63..319).contains(&dest.0.y) {
                    continue;
                }
                if let Some(d) = anchor(&w, dest).await {
                    let center = dest.0.to_f64().add_raw(0.5, 0., 0.5);
                    if !w.get_nearby_players(center, 1.).await.is_empty()
                        || w.entities
                            .read()
                            .await
                            .values()
                            .any(|x| x.get_entity().pos.load().squared_distance_to_vec(center) < 1.)
                    {
                        continue;
                    }
                    self.peek(false).await;
                    e.teleport(center, 0., 0.).await;
                    e.play_sound(Sound::EntityShulkerTeleport).await;
                    face = Some(d);
                    break;
                }
            }
        }
        let Some(face) = face else {
            self.peek(false).await;
            return;
        };
        if sh.face.swap(face as u32, Relaxed) != face as u32 {
            e.send_meta_data(&[Metadata::new(16, MetaDataType::Facing, VarInt(face as i32))])
                .await;
        }
        if w.current_difficulty() == Difficulty::Peaceful {
            self.peek(false).await;
            return;
        }
        let start = e.pos.load().add_raw(0., 0.5, 0.);
        let mut players: Vec<_> = w
            .get_nearby_players(start, 16.)
            .await
            .into_values()
            .filter(|p| valid(p))
            .collect();
        players.sort_by(|a, b| {
            a.position()
                .squared_distance_to_vec(start)
                .total_cmp(&b.position().squared_distance_to_vec(start))
        });
        for p in players {
            if !clear(&w, start, p.position().add_raw(0., 1., 0.)).await {
                continue;
            }
            if !sh.open.load(Relaxed) {
                self.peek(true).await;
                sh.cooldown.store(20, Relaxed);
                return;
            }
            let timeout = sh.cooldown.load(Relaxed).saturating_sub(5);
            sh.cooldown.store(timeout, Relaxed);
            if timeout == 0 {
                let entity = w.create_entity(start, EntityType::SHULKER_BULLET);
                entity
                    .velocity
                    .store(face.opposite().to_offset().to_f64() * 0.16);
                w.spawn_entity(Arc::new(Bullet {
                    entity,
                    target: p.entity_id(),
                    age: AtomicU32::new(0),
                }))
                .await;
                e.play_sound(Sound::EntityShulkerShoot).await;
                sh.cooldown
                    .store(20 + 10 * (rand::random::<u32>() % 10), Relaxed);
            }
            return;
        }
        self.peek(false).await;
    }
}
struct Bullet {
    entity: Entity,
    target: i32,
    age: AtomicU32,
}
impl Bullet {
    async fn finish(&self) {
        self.entity.play_sound(Sound::EntityShulkerBulletHit).await;
        self.entity.remove().await;
    }
}
#[async_trait::async_trait]
impl EntityBase for Bullet {
    fn get_entity(&self) -> &Entity {
        &self.entity
    }
    fn get_living_entity(&self) -> Option<&LivingEntity> {
        None
    }
    async fn damage(&self, _amount: f32, _kind: DamageType) -> bool {
        self.finish().await;
        true
    }
    async fn tick(&self, _: &Server) {
        let e = &self.entity;
        let w = e.world.read().await.clone();
        let Some(player) = w.get_player_by_id(self.target).await else {
            e.remove().await;
            return;
        };
        if !valid(&player) || self.age.fetch_add(1, Relaxed) > 200 {
            e.remove().await;
            return;
        }
        let pos = e.pos.load();
        let aim = player.position().add_raw(0., 0.9, 0.).sub(&pos);
        let velocity = if aim.length() < 0.01 {
            aim
        } else {
            e.velocity.load() * 0.82 + aim.normalize() * 0.055
        };
        let next = pos.add(&velocity);
        if !w
            .get_block_state(&BlockPos::floored(next.x, next.y, next.z))
            .await
            .is_ok_and(|s| s.collision_shapes.is_empty())
        {
            self.finish().await;
            return;
        }
        if player
            .living_entity
            .entity
            .bounding_box
            .load()
            .squared_magnitude(next)
            < 0.04
        {
            if player
                .take_hit(
                    4.,
                    DamageType::MOB_PROJECTILE,
                    false,
                    Some(player.position().sub(&velocity)),
                )
                .await
            {
                player
                    .receive_effect(EffectType::Levitation, 200, 0, 1.)
                    .await;
            }
            self.finish().await;
            return;
        }
        e.velocity.store(velocity);
        e.sync_motion(next, velocity, 0., 0.).await;
    }
}
