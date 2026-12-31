use std::sync::Arc;

use async_trait::async_trait;
use pumpkin_data::block::{
    Block, BlockProperties, CactusLikeProperties, EnumVariants, Integer0To15,
};
use pumpkin_data::tag::Tagable;
use pumpkin_macros::pumpkin_block;
use pumpkin_world::block::BlockDirection;
use pumpkin_world::chunk::TickPriority;

use crate::block::pumpkin_block::PumpkinBlock;
use crate::world::BlockFlags;
use crate::world::World;
use pumpkin_util::math::position::BlockPos;

#[pumpkin_block("minecraft:sugar_cane")]
pub struct SugarCaneBlock;

#[async_trait]
impl PumpkinBlock for SugarCaneBlock {
    async fn on_scheduled_tick(&self, world: &Arc<World>, _block: &Block, pos: &BlockPos) {
        if let Ok((current, state)) = world.get_block_and_block_state(pos).await
            && current == Block::SUGAR_CANE
            && !self.can_place_at(world, pos).await
        {
            world
                .break_if_unchanged(pos, None, BlockFlags::NOTIFY_ALL, Some(state.id))
                .await;
        }
    }

    fn has_random_tick(&self) -> bool {
        true
    }

    async fn random_tick(&self, block: &Block, world: &Arc<World>, pos: &BlockPos) {
        if let Ok(above) = world.get_block_state(&pos.up()).await
            && above.air
        {
            let mut height = 1;
            while world
                .get_block(&BlockPos::new(pos.0.x, pos.0.y - height, pos.0.z))
                .await
                .is_ok_and(|b| b == Block::SUGAR_CANE)
            {
                height += 1;
                if height >= 3 {
                    return;
                }
            }
            let Ok((base, current)) = world.get_block_and_block_state(pos).await else {
                return;
            };
            if base != Block::SUGAR_CANE {
                return;
            }
            let state_id = current.id;
            let age = CactusLikeProperties::from_state_id(state_id, block).age;
            if age == Integer0To15::L15 {
                world
                    .commit_block_group(
                        &std::collections::HashMap::from([(*pos, state_id), (pos.up(), above.id)]),
                        &[
                            (*pos, Block::SUGAR_CANE.default_state_id),
                            (pos.up(), Block::SUGAR_CANE.default_state_id),
                        ],
                        BlockFlags::NOTIFY_ALL,
                    )
                    .await;
            } else {
                let props = CactusLikeProperties {
                    age: Integer0To15::from_index(age.to_index() + 1),
                };
                world
                    .replace_block_state(
                        pos,
                        state_id,
                        props.to_state_id(block),
                        BlockFlags::NOTIFY_LISTENERS,
                    )
                    .await;
            }
        }
    }

    async fn get_state_for_neighbor_update(
        &self,
        world: &World,
        block: &Block,
        state: u16,
        pos: &BlockPos,
        _direction: &BlockDirection,
        _neighbor_pos: &BlockPos,
        _neighbor_state: u16,
    ) -> u16 {
        if !self.can_place_at(world, pos).await {
            world
                .schedule_block_tick(block, *pos, 1, TickPriority::Normal)
                .await;
        }
        state
    }

    async fn can_place_at(&self, world: &World, pos: &BlockPos) -> bool {
        let Ok(block) = world.get_block(&pos.down()).await else {
            return false;
        };

        if block == Block::SUGAR_CANE {
            return true;
        }

        if block.is_tagged_with("minecraft:dirt") == Some(true)
            || block.is_tagged_with("minecraft:sand") == Some(true)
        {
            for direction in BlockDirection::horizontal() {
                if world
                    .get_block_and_block_state(&pos.down().offset(direction.to_offset()))
                    .await
                    .is_ok_and(|(b, s)| {
                        b == Block::FROSTED_ICE || crate::block::fixtures::contains_water(&b, s.id)
                    })
                {
                    return true;
                }
            }
        }
        false
    }
}
