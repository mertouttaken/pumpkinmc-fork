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
    let cfg = &pumpkin_config::advanced_config().entities;
    let min = cfg.fishing_min_wait_ticks.max(20);
    let max = cfg.fishing_max_wait_ticks.max(min);
    (rand::thread_rng().gen_range(min..=max) - i32::from(lure) * 100).max(20)
}
// Java fishing uses adjusted weights, not independent percentage checks.
fn catch(luck: i32, open: bool, jungle: bool) -> ItemStack {
    let mut rng = rand::thread_rng();
    let junk = (10 - 2 * luck).max(0);
    let treasure = if open { (5 + 2 * luck).max(0) } else { 0 };
    let fish = (85 - luck).max(0);
    let total = junk + treasure + fish;
    let roll = rng.gen_range(0..total.max(1));
    if roll < junk {
        let item = match rng.gen_range(0..if jungle { 110 } else { 100 }) {
            0..=16 => Item::LILY_PAD,
            17..=26 => Item::LEATHER_BOOTS,
            27..=36 => Item::LEATHER,
            37..=46 => Item::BONE,
            47..=56 => Item::POTION,
            57..=61 => Item::STRING,
            62..=63 => Item::FISHING_ROD,
            64..=73 => Item::BOWL,
            74..=78 => Item::STICK,
            79 => Item::INK_SAC,
            80..=89 => Item::TRIPWIRE_HOOK,
            90..=99 => Item::ROTTEN_FLESH,
            _ => Item::BAMBOO,
        };
        let mut stack = ItemStack::new(if item.id == Item::INK_SAC.id { 10 } else { 1 }, item);
        if stack.item.id == Item::POTION.id {
            stack.patch.added.push((41, vec![1, 0, 0, 0, 0]));
        }
        if let Some(max) = super::survival::durability_limit(&stack) {
            super::survival::set_item_damage(&mut stack, rng.gen_range((max / 10).max(1)..max));
        }
        return stack;
    }
    if roll < junk + treasure {
        let item = [
            Item::BOW,
            Item::FISHING_ROD,
            Item::NAME_TAG,
            Item::NAUTILUS_SHELL,
            Item::SADDLE,
            Item::BOOK,
        ][rng.gen_range(0..6)]
        .clone();
        return super::enchanting::fishing_loot(ItemStack::new(1, item));
    }
    ItemStack::new(
        1,
        match rng.gen_range(0..100) {
            0..=59 => Item::COD,
            60..=84 => Item::SALMON,
            85..=97 => Item::PUFFERFISH,
            _ => Item::TROPICAL_FISH,
        },
    )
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
                use pumpkin_data::entity::EffectType;
                let effects = self.living_entity.active_effects.lock().await;
                let amp = |kind| effects.get(&kind).map_or(0, |e| 1 + i32::from(e.amplifier));
                let luck = i32::from(level(rod, "luck_of_the_sea")) + amp(EffectType::Luck)
                    - amp(EffectType::Unluck);
                drop(effects);
                let (chunk, _) = p.chunk_and_chunk_relative_position();
                let section = (p.0.y.div_euclid(16) + 4) as usize;
                let jungle = world
                    .section_biome_id(chunk, section, p)
                    .await
                    .and_then(|id| pumpkin_registry::SYNCED_REGISTRIES.biome_name(id))
                    .is_some_and(|name| {
                        matches!(
                            name.trim_start_matches("minecraft:"),
                            "jungle" | "sparse_jungle" | "bamboo_jungle"
                        )
                    });
                let caught = catch(luck, open, jungle);
                self.advancement_event("fishing_rod_hooked", caught.item.registry_key)
                    .await;
                self.return_stack(caught).await;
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
        if super::ai::path::loaded_state(&world, at)
            .await
            .and_then(pumpkin_data::block::Block::from_state_id)
            .is_some_and(|b| b.name == "water")
        {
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
            if super::ai::path::loaded_state(&world, BlockPos::floored(next.x, next.y, next.z))
                .await
                .and_then(pumpkin_world::block::registry::get_state_by_state_id)
                .is_some_and(|s| s.collision_shapes.is_empty())
            {
                h.entity.teleport(next, 0., 0.).await;
                h.velocity = h.velocity.multiply(0.92, 0.92, 0.92).add_raw(0., -0.03, 0.);
            } else {
                h.velocity = Vector3::new(0., -0.03, 0.);
            }
        }
    }
}
