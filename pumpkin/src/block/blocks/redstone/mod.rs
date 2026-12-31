use std::sync::Arc;

/**
 * This implementation is heavily based on <https://github.com/MCHPR/MCHPRS>
 * Updated to fit pumpkin by 4lve
 */
use pumpkin_data::block::{Block, BlockState};
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::{
    block::{
        BlockDirection,
        registry::{
            get_block_and_state_by_state_id, get_block_id_by_state_id, get_state_by_state_id,
        },
    },
    coordinates::ChunkRelativeBlockCoordinates,
};

use crate::world::World;

pub(crate) mod buttons;
pub(crate) mod comparator;
pub(crate) mod copper_bulb;
pub(crate) mod daylight_detector;
pub(crate) mod dispenser;
pub(crate) mod lever;
pub(crate) mod note_block;
pub(crate) mod observer;
pub(crate) mod piston;
pub(crate) mod plates;
pub(crate) mod redstone_block;
pub(crate) mod redstone_lamp;
pub(crate) mod redstone_torch;
pub(crate) mod redstone_wire;
pub(crate) mod repeater;
pub(crate) mod sculk_sensor;
pub(crate) mod target_block;
pub(crate) mod tripwire;
pub(crate) mod turbo;

pub async fn update_wire_neighbors(world: &Arc<World>, pos: &BlockPos) {
    for direction in &BlockDirection::all() {
        let neighbor_pos = pos.offset(direction.to_offset());
        if let Ok(block) = world.get_block(&neighbor_pos).await {
            world
                .block_registry
                .on_neighbor_update(world, &block, &neighbor_pos, &block, true)
                .await;
        }
        for n_direction in &BlockDirection::all() {
            let n_neighbor_pos = neighbor_pos.offset(n_direction.to_offset());
            if let Ok(block) = world.get_block(&n_neighbor_pos).await {
                world
                    .block_registry
                    .on_neighbor_update(world, &block, &n_neighbor_pos, &block, true)
                    .await;
            }
        }
    }
}

pub async fn get_redstone_power(
    block: &Block,
    state: &BlockState,
    world: &World,
    pos: BlockPos,
    facing: &BlockDirection,
) -> u8 {
    if state.is_solid {
        return std::cmp::max(
            get_max_strong_power(world, &pos, true).await,
            get_weak_power(block, state, world, &pos, facing, true).await,
        );
    }
    get_weak_power(block, state, world, &pos, facing, true).await
}

async fn get_redstone_power_no_dust(
    block: &Block,
    state: &BlockState,
    world: &World,
    pos: BlockPos,
    facing: &BlockDirection,
) -> u8 {
    if state.is_solid {
        return std::cmp::max(
            get_max_strong_power(world, &pos, false).await,
            get_weak_power(block, state, world, &pos, facing, false).await,
        );
    }
    get_weak_power(block, state, world, &pos, facing, false).await
}

/// Reads all 6 cardinal neighbors around `pos`, batching same-chunk reads under one lock.
async fn cardinal_neighbor_states(
    world: &World,
    pos: &BlockPos,
) -> [(BlockDirection, BlockPos, Option<u16>); 6] {
    let dirs = BlockDirection::all();
    let (center_chunk, _) = pos.chunk_and_chunk_relative_position();
    let mut out = [(BlockDirection::Down, *pos, None); 6];
    let mut cross_chunk = [false; 6];
    let loaded = world
        .level
        .try_get_chunk(center_chunk)
        .map(|c| c.value().clone());
    if let Some(chunk) = loaded {
        let guard = chunk.read().await;
        for (i, side) in dirs.into_iter().enumerate() {
            let side_pos = pos.offset(side.to_offset());
            let (side_chunk, rel) = side_pos.chunk_and_chunk_relative_position();
            if side_chunk == center_chunk {
                let state = (-64..320)
                    .contains(&side_pos.0.y)
                    .then(|| {
                        guard
                            .blocks
                            .get_block(ChunkRelativeBlockCoordinates::from(rel))
                    })
                    .flatten();
                out[i] = (side, side_pos, state);
            } else {
                out[i] = (side, side_pos, None);
                cross_chunk[i] = true;
            }
        }
    } else {
        for (i, side) in dirs.into_iter().enumerate() {
            let side_pos = pos.offset(side.to_offset());
            out[i] = (side, side_pos, None);
            cross_chunk[i] = true;
        }
    }
    for i in 0..6 {
        if cross_chunk[i] {
            out[i].2 = world.get_block_state_id(&out[i].1).await.ok();
        }
    }
    out
}

async fn get_max_strong_power(world: &World, pos: &BlockPos, dust_power: bool) -> u8 {
    let mut max_power = 0;
    for (side, side_pos, state_id) in cardinal_neighbor_states(world, pos).await {
        let Some(state_id) = state_id else {
            continue;
        };
        if state_id == 0 {
            continue;
        }
        let Some(block_id) = get_block_id_by_state_id(state_id) else {
            continue;
        };
        if block_id != Block::TRAPPED_CHEST.id && !world.block_registry.can_emit_redstone(block_id)
        {
            continue;
        }
        if !dust_power && block_id == Block::REDSTONE_WIRE.id {
            continue;
        }
        let Some((block, state)) = get_block_and_state_by_state_id(state_id) else {
            continue;
        };
        max_power = max_power
            .max(get_strong_power(&block, &state, world, &side_pos, &side, dust_power).await);
        if max_power == 15 {
            break;
        }
    }
    max_power
}

async fn get_max_weak_power(world: &World, pos: &BlockPos, dust_power: bool) -> u8 {
    let mut max_power = 0;
    for (side, side_pos, state_id) in cardinal_neighbor_states(world, pos).await {
        let Some(state_id) = state_id else {
            continue;
        };
        if state_id == 0 {
            continue;
        }
        let Some(block_id) = get_block_id_by_state_id(state_id) else {
            continue;
        };
        if block_id != Block::TRAPPED_CHEST.id && !world.block_registry.can_emit_redstone(block_id)
        {
            continue;
        }
        if !dust_power && block_id == Block::REDSTONE_WIRE.id {
            continue;
        }
        let Some((block, state)) = get_block_and_state_by_state_id(state_id) else {
            continue;
        };
        max_power = max_power
            .max(get_weak_power(&block, &state, world, &side_pos, &side, dust_power).await);
        if max_power == 15 {
            break;
        }
    }
    max_power
}

async fn get_weak_power(
    block: &Block,
    state: &BlockState,
    world: &World,
    pos: &BlockPos,
    side: &BlockDirection,
    dust_power: bool,
) -> u8 {
    if block.name == "trapped_chest" {
        return world
            .open_containers
            .read()
            .await
            .by_pos_named(*pos, "trapped_chest")
            .map_or(0, |(_, c)| c.get_number_of_players().min(15) as u8);
    }
    if !dust_power && block == &Block::REDSTONE_WIRE {
        return 0;
    }
    world
        .block_registry
        .get_weak_redstone_power(block, world, pos, state, side)
        .await
}

async fn get_strong_power(
    block: &Block,
    state: &BlockState,
    world: &World,
    pos: &BlockPos,
    side: &BlockDirection,
    dust_power: bool,
) -> u8 {
    if block.name == "trapped_chest" {
        return world
            .open_containers
            .read()
            .await
            .by_pos_named(*pos, "trapped_chest")
            .map_or(0, |(_, c)| c.get_number_of_players().min(15) as u8);
    }
    if !dust_power && block == &Block::REDSTONE_WIRE {
        return 0;
    }
    world
        .block_registry
        .get_strong_redstone_power(block, world, pos, state, side)
        .await
}

pub async fn block_receives_redstone_power(world: &World, pos: &BlockPos) -> bool {
    for (face, neighbor_pos, state_id) in cardinal_neighbor_states(world, pos).await {
        let Some(state_id) = state_id else {
            continue;
        };
        if state_id == 0 {
            continue;
        }
        let Some(state) = get_state_by_state_id(state_id) else {
            continue;
        };
        let Some(block_id) = get_block_id_by_state_id(state_id) else {
            continue;
        };
        if !state.is_solid
            && block_id != Block::TRAPPED_CHEST.id
            && !world.block_registry.can_emit_redstone(block_id)
        {
            continue;
        }
        let Some(block) = Block::from_id(block_id) else {
            continue;
        };
        if get_redstone_power(&block, &state, world, neighbor_pos, &face).await > 0 {
            return true;
        }
    }
    false
}

pub fn is_diode(block: &Block) -> bool {
    block == &Block::REPEATER || block == &Block::COMPARATOR
}

pub async fn diode_get_input_strength(
    world: &World,
    pos: &BlockPos,
    facing: &BlockDirection,
) -> u8 {
    let input_pos = pos.offset(facing.to_offset());
    let Ok((input_block, input_state)) = world.get_block_and_block_state(&input_pos).await else {
        return 0;
    };
    let power: u8 = get_redstone_power(&input_block, &input_state, world, input_pos, facing).await;
    if power == 0 && input_state.is_solid {
        return get_max_weak_power(world, &input_pos, true).await;
    }
    power
}
