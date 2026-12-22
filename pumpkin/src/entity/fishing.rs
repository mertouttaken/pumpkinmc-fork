use crate::entity::{
    Entity, enchanting::level, experience_orb::ExperienceOrbEntity, player::Player,
};
use pumpkin_data::{entity::EntityType, item::Item, sound::Sound};
use pumpkin_protocol::client::play::{MetaDataType, Metadata};
use pumpkin_util::{
    GameMode,
    math::{position::BlockPos, vector3::Vector3},
};
use pumpkin_world::item::ItemStack;
use rand::Rng;
use std::sync::{Arc, atomic::Ordering::Relaxed};

pub struct Hook {
    pub entity: Arc<Entity>,
    velocity: Vector3<f64>,
    wait: i32,
    bite: i32,
    age: i32,
    lure: u8,
}
fn delay(lure: u8) -> i32 {
    (rand::thread_rng().gen_range(100..=600) - i32::from(lure) * 100).max(20)
}
fn catch(luck: u8, open: bool) -> Item {
    let mut rng = rand::thread_rng();
    let n = rng.gen_range(0..100);
    let bonus = i32::from(luck.min(3)) * 2;
    if open && n < 5 + bonus {
        return [
            Item::BOW,
            Item::FISHING_ROD,
            Item::NAME_TAG,
            Item::NAUTILUS_SHELL,
            Item::SADDLE,
            Item::BOOK,
        ][rng.gen_range(0..6)]
        .clone();
    }
    if n >= 90 + bonus {
        return [
            Item::LILY_PAD,
            Item::LEATHER,
            Item::LEATHER_BOOTS,
            Item::STICK,
            Item::BOWL,
            Item::STRING,
            Item::ROTTEN_FLESH,
            Item::BONE,
            Item::TRIPWIRE_HOOK,
            Item::INK_SAC,
        ][rng.gen_range(0..10)]
        .clone();
    }
    match rng.gen_range(0..100) {
        0..=59 => Item::COD,
        60..=84 => Item::SALMON,
        85..=97 => Item::PUFFERFISH,
        _ => Item::TROPICAL_FISH,
    }
}
// Each 5x5 layer must be uniform. Air (including lily pads) may only follow water.
async fn open_water(world: &crate::world::World, center: BlockPos) -> bool {
    let mut above_water = false;
    for y in -1..=2 {
        let mut layer = None;
        for x in -2..=2 {
            for z in -2..=2 {
                let at = BlockPos::new(center.0.x + x, center.0.y + y, center.0.z + z);
                let Ok((block, state)) = world.get_block_and_block_state(&at).await else {
                    return false;
                };
                let air = state.air || block.name == "lily_pad";
                if layer.is_some_and(|previous| previous != air) {
                    return false;
                }
                layer = Some(air);
                if air {
                    if y <= 0 {
                        return false;
                    }
                    above_water = true;
                    continue;
                }
                if above_water || !state.collision_shapes.is_empty() {
                    return false;
                }
                let source = match block.name {
                    "water" => state.id == pumpkin_data::block::Block::WATER.default_state_id,
                    "bubble_column" | "kelp" | "kelp_plant" | "seagrass" | "tall_seagrass" => true,
                    _ => crate::block::fixtures::prop(&block, state.id, "waterlogged") == "true",
                };
                if !source {
                    return false;
                }
            }
        }
    }
    true
}

impl Player {
    pub async fn fish(&self, slot: usize, rod: &ItemStack) {
        let world = self.world().await;
        let mut state = self.hook.lock().await;
        if let Some(h) = state.take() {
            drop(state);
            h.entity.remove().await;
            self.living_entity
                .entity
                .play_sound(Sound::EntityFishingBobberRetrieve)
                .await;
            if h.bite > 0 && self.position().squared_distance_to_vec(h.entity.pos.load()) <= 1024. {
                let p = h.entity.block_pos.load();
                let open = open_water(&world, p).await;
                let item = catch(level(rod, "luck_of_the_sea"), open);
                self.return_stack(super::enchanting::fishing_loot(ItemStack::new(
                    if item.id == Item::INK_SAC.id { 10 } else { 1 },
                    item,
                )))
                .await;
                let amount = rand::thread_rng().gen_range(1..=6);
                ExperienceOrbEntity::spawn(&world, self.position(), amount).await;
                self.wear(slot, rod).await;
            }
            return;
        }
        let e = &self.living_entity.entity;
        let pitch = f64::from(e.pitch.load()).to_radians();
        let yaw = f64::from(e.yaw.load()).to_radians();
        let v = Vector3::new(
            -yaw.sin() * pitch.cos(),
            -pitch.sin(),
            yaw.cos() * pitch.cos(),
        );
        let origin = self.position().add_raw(v.x * 0.35, 1.52, v.z * 0.35);
        let hook = Arc::new(world.create_entity(origin, EntityType::FISHING_BOBBER));
        hook.spawn_data.store(self.entity_id(), Relaxed);
        let velocity = v.multiply(0.72, 0.72, 0.72);
        hook.velocity.store(velocity);
        world.spawn_entity(hook.clone()).await;
        hook.velocity.store(Vector3::new(0., 0., 0.));
        e.play_sound(Sound::EntityFishingBobberThrow).await;
        let lure = level(rod, "lure");
        *state = Some(Hook {
            entity: hook,
            velocity,
            age: 0,
            bite: 0,
            wait: delay(lure),
            lure,
        });
    }
    pub async fn tick_fishing(&self) {
        let mut state = self.hook.lock().await;
        let Some(h) = state.as_mut() else {
            return;
        };
        let p = h.entity.pos.load();
        if self.position().squared_distance_to_vec(p) > 1024.
            || self.living_entity.health.load() <= 0.
            || self.gamemode.load() == GameMode::Spectator
            || !(self
                .hand_stack(0)
                .await
                .is_some_and(|(_, s)| s.item.id == Item::FISHING_ROD.id)
                || self
                    .hand_stack(1)
                    .await
                    .is_some_and(|(_, s)| s.item.id == Item::FISHING_ROD.id))
        {
            h.entity.remove().await;
            state.take();
            return;
        }
        let world = self.world().await;
        h.age += 1;
        let at = BlockPos::floored(p.x, p.y, p.z);
        if world.get_block(&at).await.is_ok_and(|b| b.name == "water") {
            h.velocity = Vector3::new(0., 0., 0.);
            if h.bite > 0 {
                h.bite -= 1;
                if h.bite == 0 {
                    h.wait = delay(h.lure);
                    h.entity
                        .send_meta_data(&[Metadata::new(9, MetaDataType::Boolean, false)])
                        .await;
                }
            } else {
                h.wait -= 1;
                if h.wait <= 0 {
                    h.bite = rand::thread_rng().gen_range(20..=40);
                    h.entity.play_sound(Sound::EntityFishingBobberSplash).await;
                    h.entity
                        .send_meta_data(&[Metadata::new(9, MetaDataType::Boolean, true)])
                        .await;
                }
            }
            let y = f64::from(at.0.y) + if h.bite > 0 { 0.52 } else { 0.88 };
            if (p.y - y).abs() > 0.01 {
                h.entity.teleport(Vector3::new(p.x, y, p.z), 0., 0.).await;
            }
        } else {
            h.bite = 0;
            let next = p.add(&h.velocity);
            if world
                .get_block_state(&BlockPos::floored(next.x, next.y, next.z))
                .await
                .is_ok_and(|s| s.collision_shapes.is_empty())
            {
                h.entity.teleport(next, 0., 0.).await;
                h.velocity = h.velocity.multiply(0.92, 0.92, 0.92).add_raw(0., -0.03, 0.);
            } else {
                h.velocity = Vector3::new(0., -0.03, 0.);
            }
        }
    }
}
