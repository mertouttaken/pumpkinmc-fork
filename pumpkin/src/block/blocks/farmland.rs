use crate::{
    block::fixtures::{contains_water, prop, state},
    entity::ai::path::loaded_state,
};
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::{
    block::registry::get_block_and_state_by_state_id, coordinates::ChunkRelativeBlockCoordinates,
};
use std::{collections::HashMap, sync::Arc};

use crate::block::pumpkin_block::PumpkinBlock;
use crate::server::Server;
use crate::world::BlockFlags;
use crate::world::World;
use async_trait::async_trait;
use pumpkin_data::block::Block;
use pumpkin_data::block::HorizontalFacing;
use pumpkin_macros::pumpkin_block;
use pumpkin_protocol::server::play::SUseItemOn;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::block::BlockDirection;
use pumpkin_world::chunk::TickPriority;

#[pumpkin_block("minecraft:farmland")]
pub struct FarmLandBlock;

fn blocked(id: u16) -> bool {
    get_block_and_state_by_state_id(id).is_some_and(|(b, s)| {
        s.is_solid && !b.name.ends_with("_fence_gate") && b.name != "moving_piston"
    })
}

// Sample each loaded chunk once. Irrigation never loads a neighboring island.
async fn irrigated(world: &World, pos: BlockPos) -> bool {
    let rain = world.weather.lock().await.raining;
    if rain {
        let (key, rel) = pos.chunk_and_chunk_relative_position();
        if let Some(chunk) = world.level.try_get_chunk(key).map(|c| c.value().clone()) {
            let chunk = chunk.read().await;
            if (pos.0.y + 1..320).all(|y| {
                let at = ChunkRelativeBlockCoordinates::from(Vector3::new(rel.x, y, rel.z));
                chunk
                    .blocks
                    .get_block(at)
                    .and_then(get_block_and_state_by_state_id)
                    .is_some_and(|(b, s)| !s.is_solid && !contains_water(&b, s.id))
            }) {
                return true;
            }
        }
    }
    let mut cells = HashMap::new();
    for dx in -4..=4 {
        for dz in -4..=4 {
            let (key, rel) = pos
                .offset(Vector3::new(dx, 0, dz))
                .chunk_and_chunk_relative_position();
            cells.entry(key).or_insert_with(Vec::new).push(rel);
        }
    }
    for (key, columns) in cells {
        let Some(chunk) = world.level.try_get_chunk(key).map(|c| c.value().clone()) else {
            continue;
        };
        let chunk = chunk.read().await;
        for rel in columns {
            for y in pos.0.y..=(pos.0.y + 1).min(319) {
                let at = ChunkRelativeBlockCoordinates::from(Vector3::new(rel.x, y, rel.z));
                if let Some(id) = chunk.blocks.get_block(at)
                    && Block::from_state_id(id).is_some_and(|b| contains_water(&b, id))
                {
                    return true;
                }
            }
        }
    }
    false
}

#[async_trait]
impl PumpkinBlock for FarmLandBlock {
    async fn on_scheduled_tick(&self, world: &Arc<World>, _block: &Block, pos: &BlockPos) {
        if let Some(id) = loaded_state(world, *pos).await
            && Block::from_state_id(id).is_some_and(|b| b.id == Block::FARMLAND.id)
            && let Some(above) = loaded_state(world, pos.up()).await
            && blocked(above)
        {
            world
                .commit_block_group(
                    &HashMap::from([(*pos, id), (pos.up(), above)]),
                    &[(*pos, Block::DIRT.default_state_id)],
                    BlockFlags::NOTIFY_ALL,
                )
                .await;
        }
    }

    fn has_random_tick(&self) -> bool {
        true
    }

    async fn random_tick(&self, block: &Block, world: &Arc<World>, pos: &BlockPos) {
        let Some(id) = loaded_state(world, *pos).await else {
            return;
        };
        if !Block::from_state_id(id).is_some_and(|b| b.id == block.id) {
            return;
        }
        let Some(above) = loaded_state(world, pos.up()).await else {
            return;
        };
        let moisture = prop(block, id, "moisture").parse::<u8>().unwrap_or(0);
        let next = if blocked(above) {
            Block::DIRT.default_state_id
        } else if irrigated(world, *pos).await {
            if moisture == 7 {
                return;
            }
            state(block, id, &[("moisture", "7")])
        } else if moisture > 0 {
            state(block, id, &[("moisture", &(moisture - 1).to_string())])
        } else {
            if Block::from_state_id(above).is_some_and(|b| {
                super::crops::FARMLAND_CROPS.contains(&b.name) || b.name == "pitcher_crop"
            }) {
                return;
            }
            Block::DIRT.default_state_id
        };
        let flags = if next == Block::DIRT.default_state_id {
            BlockFlags::NOTIFY_ALL
        } else {
            BlockFlags::NOTIFY_LISTENERS
        };
        world
            .commit_block_group(
                &HashMap::from([(*pos, id), (pos.up(), above)]),
                &[(*pos, next)],
                flags,
            )
            .await;
    }

    async fn on_place(
        &self,
        _server: &Server,
        world: &World,
        block: &Block,
        _face: &BlockDirection,
        pos: &BlockPos,
        _use_item_on: &SUseItemOn,
        _player_direction: &HorizontalFacing,
        _other: bool,
    ) -> u16 {
        if !self.can_place_at(world, pos).await {
            return Block::DIRT.default_state_id;
        }
        block.default_state_id
    }

    async fn get_state_for_neighbor_update(
        &self,
        world: &World,
        block: &Block,
        state: u16,
        pos: &BlockPos,
        direction: &BlockDirection,
        _neighbor_pos: &BlockPos,
        _neighbor_state: u16,
    ) -> u16 {
        if direction == &BlockDirection::Up && !self.can_place_at(world, pos).await {
            world
                .schedule_block_tick(block, *pos, 1, TickPriority::Normal)
                .await;
        }
        state
    }

    async fn can_place_at(&self, world: &World, pos: &BlockPos) -> bool {
        loaded_state(world, pos.up())
            .await
            .is_some_and(|id| !blocked(id))
    }
}
