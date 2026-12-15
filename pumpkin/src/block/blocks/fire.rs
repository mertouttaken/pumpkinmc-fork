use std::sync::Arc;

use async_trait::async_trait;
use pumpkin_data::block::{
    Block, BlockProperties, Boolean, EnumVariants, FireLikeProperties, Integer0To15,
};
use pumpkin_macros::pumpkin_block;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::{block::BlockDirection, chunk::TickPriority};

use crate::{
    block::{blocks::tnt::TNTBlock, pumpkin_block::PumpkinBlock},
    world::{BlockFlags, World},
};

type FireProps = FireLikeProperties;

#[pumpkin_block("minecraft:fire")]
pub struct FireBlock;

/// Returns `(encouragement, flammability)` matching vanilla FireBlock tables.
/// `encouragement` controls how easily fire spreads to air adjacent to this block;
/// `flammability` controls how fast this block burns away when next to fire.
fn fire_stats(name: &str) -> (u16, u16) {
    if name.ends_with("_planks")
        || name.ends_with("_fence")
        || name.ends_with("_fence_gate")
        || name.ends_with("_slab") && is_wood_prefix(name)
        || name.ends_with("_stairs") && is_wood_prefix(name)
    {
        return (5, 20);
    }
    if (name.ends_with("_log") || name.ends_with("_wood") || name.ends_with("_stem"))
        && !name.contains("crimson")
        && !name.contains("warped")
    {
        return (5, 5);
    }
    if name.ends_with("_leaves") {
        return (30, 60);
    }
    if name.ends_with("_wool") {
        return (30, 60);
    }
    if name.ends_with("_carpet") {
        return (60, 20);
    }
    match name {
        "tnt" => (15, 100),
        "bookshelf" | "lectern" | "bee_nest" | "beehive" => (30, 20),
        "hay_block" | "dried_kelp_block" => (60, 20),
        "bamboo" | "scaffolding" => (60, 60),
        "vine" | "short_grass" | "tall_grass" | "fern" | "large_fern" | "dead_bush"
        | "dandelion" | "poppy" | "sunflower" | "lilac" | "rose_bush" | "peony" => (60, 100),
        "coal_block" => (5, 5),
        "target" => (15, 20),
        "composter" | "chiseled_bookshelf" => (5, 20),
        _ => (0, 0),
    }
}

fn is_wood_prefix(name: &str) -> bool {
    name.starts_with("oak_")
        || name.starts_with("spruce_")
        || name.starts_with("birch_")
        || name.starts_with("jungle_")
        || name.starts_with("acacia_")
        || name.starts_with("dark_oak_")
        || name.starts_with("mangrove_")
        || name.starts_with("cherry_")
        || name.starts_with("bamboo_")
        || name.starts_with("pale_oak_")
}

fn is_infinite_burn_base(name: &str) -> bool {
    matches!(name, "netherrack" | "magma_block")
}

async fn has_flammable_neighbor(world: &World, pos: &BlockPos) -> bool {
    for dir in BlockDirection::all() {
        let neighbor = pos.offset(dir.to_offset());
        if world
            .get_block(&neighbor)
            .await
            .is_ok_and(|b| fire_stats(b.name).0 > 0)
        {
            return true;
        }
    }
    false
}

async fn can_survive(world: &World, pos: &BlockPos) -> bool {
    if world
        .get_block_state(&pos.down())
        .await
        .is_ok_and(|s| s.is_solid)
    {
        return true;
    }
    has_flammable_neighbor(world, pos).await
}

async fn build_fire_state(world: &World, pos: &BlockPos, age: Integer0To15) -> u16 {
    let mut props = FireProps::default(&Block::FIRE);
    props.age = age;
    let solid_below = world
        .get_block_state(&pos.down())
        .await
        .is_ok_and(|s| s.is_solid);
    if !solid_below {
        props.north = Boolean::from_bool(
            world
                .get_block(&pos.offset(BlockDirection::North.to_offset()))
                .await
                .is_ok_and(|b| fire_stats(b.name).0 > 0),
        );
        props.south = Boolean::from_bool(
            world
                .get_block(&pos.offset(BlockDirection::South.to_offset()))
                .await
                .is_ok_and(|b| fire_stats(b.name).0 > 0),
        );
        props.east = Boolean::from_bool(
            world
                .get_block(&pos.offset(BlockDirection::East.to_offset()))
                .await
                .is_ok_and(|b| fire_stats(b.name).0 > 0),
        );
        props.west = Boolean::from_bool(
            world
                .get_block(&pos.offset(BlockDirection::West.to_offset()))
                .await
                .is_ok_and(|b| fire_stats(b.name).0 > 0),
        );
        props.up = Boolean::from_bool(
            world
                .get_block(&pos.up())
                .await
                .is_ok_and(|b| fire_stats(b.name).0 > 0),
        );
    }
    props.to_state_id(&Block::FIRE)
}

async fn is_rain_extinguishing(world: &World, pos: &BlockPos) -> bool {
    let raining = world.weather.lock().await.raining;
    if !raining {
        return false;
    }
    // Check if any solid block sits above the fire up to build height.
    for y in (pos.0.y + 1)..320 {
        let check = BlockPos::new(pos.0.x, y, pos.0.z);
        match world.get_block_state(&check).await {
            Ok(s) if !s.air => return false,
            Err(_) => return false,
            _ => {}
        }
    }
    true
}

fn next_fire_delay() -> u16 {
    30 + u16::from(rand::random::<u8>() % 10)
}

async fn try_burn_neighbor(world: &Arc<World>, neighbor: BlockPos, chance_bound: u16, age: u16) {
    let Ok(block) = world.get_block(&neighbor).await else {
        return;
    };
    let (_, flammability) = fire_stats(block.name);
    if flammability == 0 {
        return;
    }
    if (rand::random::<u16>() % chance_bound) < flammability {
        if block.id == Block::TNT.id {
            TNTBlock::prime(world, &neighbor).await;
            return;
        }
        let raining = is_rain_extinguishing(world, &neighbor).await;
        if !raining && (rand::random::<u16>() % (age + 10)) < 5 {
            let new_age = (age + (rand::random::<u16>() % 5) / 4).min(15);
            let fire_state =
                build_fire_state(world, &neighbor, Integer0To15::from_index(new_age)).await;
            world
                .set_block_state(&neighbor, fire_state, BlockFlags::NOTIFY_ALL)
                .await;
        } else {
            world
                .set_block_state(
                    &neighbor,
                    Block::AIR.default_state_id,
                    BlockFlags::NOTIFY_ALL,
                )
                .await;
        }
    }
}

#[async_trait]
impl PumpkinBlock for FireBlock {
    async fn placed(
        &self,
        world: &Arc<World>,
        block: &Block,
        _state_id: u16,
        pos: &BlockPos,
        _old_state_id: u16,
        _notify: bool,
    ) {
        if !can_survive(world, pos).await {
            world
                .set_block_state(pos, Block::AIR.default_state_id, BlockFlags::NOTIFY_ALL)
                .await;
            return;
        }
        world
            .schedule_block_tick(block, *pos, next_fire_delay(), TickPriority::Normal)
            .await;
    }

    async fn on_neighbor_update(
        &self,
        world: &Arc<World>,
        block: &Block,
        pos: &BlockPos,
        _source_block: &Block,
        _notify: bool,
    ) {
        if !can_survive(world, pos).await {
            world
                .set_block_state(pos, Block::AIR.default_state_id, BlockFlags::NOTIFY_ALL)
                .await;
            return;
        }
        if !world.is_block_tick_scheduled(pos, block).await {
            world
                .schedule_block_tick(block, *pos, next_fire_delay(), TickPriority::Normal)
                .await;
        }
    }

    async fn on_scheduled_tick(&self, world: &Arc<World>, block: &Block, pos: &BlockPos) {
        if !pumpkin_config::advanced_config()
            .world_physics
            .fire_spread_enabled
        {
            return;
        }
        let do_fire_tick = world
            .gamerules
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .do_fire_tick;
        if !do_fire_tick {
            return;
        }

        let Ok((current_block, state)) = world.get_block_and_block_state(pos).await else {
            return;
        };
        if current_block.id != block.id {
            return;
        }
        if !can_survive(world, pos).await {
            world
                .set_block_state(pos, Block::AIR.default_state_id, BlockFlags::NOTIFY_ALL)
                .await;
            return;
        }

        let infinite = world
            .get_block(&pos.down())
            .await
            .is_ok_and(|b| is_infinite_burn_base(b.name));

        let props = FireProps::from_state_id(state.id, block);
        let age = props.age.to_index();

        if !infinite
            && is_rain_extinguishing(world, pos).await
            && rand::random::<f32>() < 0.2 + f32::from(age) * 0.03
        {
            world
                .set_block_state(pos, Block::AIR.default_state_id, BlockFlags::NOTIFY_ALL)
                .await;
            return;
        }

        let next_age = (age + u16::from(rand::random::<u8>() % 3) / 2).min(15);
        if next_age != age {
            let updated = build_fire_state(world, pos, Integer0To15::from_index(next_age)).await;
            world
                .set_block_state(pos, updated, BlockFlags::NOTIFY_LISTENERS)
                .await;
        }

        if !infinite {
            if !has_flammable_neighbor(world, pos).await {
                let solid_below = world
                    .get_block_state(&pos.down())
                    .await
                    .is_ok_and(|s| s.is_solid);
                if !solid_below || age > 3 {
                    world
                        .set_block_state(pos, Block::AIR.default_state_id, BlockFlags::NOTIFY_ALL)
                        .await;
                    return;
                }
            }
            if age == 15
                && rand::random::<u8>() % 4 == 0
                && !world
                    .get_block(&pos.down())
                    .await
                    .is_ok_and(|b| fire_stats(b.name).0 > 0)
            {
                world
                    .set_block_state(pos, Block::AIR.default_state_id, BlockFlags::NOTIFY_ALL)
                    .await;
                return;
            }
        }

        // Reschedule before spreading so this fire keeps ticking.
        world
            .schedule_block_tick(block, *pos, next_fire_delay(), TickPriority::Normal)
            .await;

        // Burn adjacent flammable blocks.
        for dir in BlockDirection::horizontal() {
            try_burn_neighbor(world, pos.offset(dir.to_offset()), 300, age).await;
        }
        try_burn_neighbor(world, pos.up(), 250, age).await;
        try_burn_neighbor(world, pos.down(), 250, age).await;

        // Spread to nearby air blocks in vanilla 3x3x6 volume (-1..=1 XZ, -1..=4 Y).
        let difficulty = u16::from(world.difficulty.load(std::sync::atomic::Ordering::Relaxed));
        for dx in -1..=1 {
            for dz in -1..=1 {
                for dy in -1..=4 {
                    if dx == 0 && dy == 0 && dz == 0 {
                        continue;
                    }
                    let target = BlockPos::new(pos.0.x + dx, pos.0.y + dy, pos.0.z + dz);
                    if !world.get_block_state(&target).await.is_ok_and(|s| s.air) {
                        continue;
                    }
                    let mut max_enc = 0u16;
                    for dir in BlockDirection::all() {
                        if let Ok(nb) = world.get_block(&target.offset(dir.to_offset())).await {
                            max_enc = max_enc.max(fire_stats(nb.name).0);
                        }
                    }
                    if max_enc == 0 {
                        continue;
                    }
                    let mut bound = 100u16;
                    if dy > 1 {
                        bound += (dy as u16 - 1) * 100;
                    }
                    let spread_chance = (max_enc + 40 + difficulty * 7) / (age + 30);
                    if spread_chance > 0
                        && (rand::random::<u16>() % bound) <= spread_chance
                        && !is_rain_extinguishing(world, &target).await
                    {
                        let new_age = (age + u16::from(rand::random::<u8>() % 5) / 4).min(15);
                        let fire_state =
                            build_fire_state(world, &target, Integer0To15::from_index(new_age))
                                .await;
                        world
                            .set_block_state(&target, fire_state, BlockFlags::NOTIFY_ALL)
                            .await;
                    }
                }
            }
        }
    }
}
