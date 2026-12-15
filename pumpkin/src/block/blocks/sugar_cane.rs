use std::sync::Arc;

use async_trait::async_trait;
use pumpkin_data::block::{
    Block, BlockProperties, CactusLikeProperties, EnumVariants, Integer0To15,
};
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
        if !self.can_place_at(world, pos).await {
            world.break_block(pos, None, BlockFlags::NOTIFY_ALL).await;
        }
    }

    async fn random_tick(&self, block: &Block, world: &Arc<World>, pos: &BlockPos) {
        if world.get_block_state(&pos.up()).await.is_ok_and(|s| s.air) {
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
            let Ok(current) = world.get_block_state(pos).await else {
                return;
            };
            let state_id = current.id;
            let age = CactusLikeProperties::from_state_id(state_id, block).age;
            if age == Integer0To15::L15 {
                world
                    .set_block_state(
                        &pos.up(),
                        Block::SUGAR_CANE.default_state_id,
                        BlockFlags::NOTIFY_ALL,
                    )
                    .await;
                let props = CactusLikeProperties {
                    age: Integer0To15::L0,
                };
                world
                    .set_block_state(pos, props.to_state_id(block), BlockFlags::NOTIFY_LISTENERS)
                    .await;
            } else {
                let props = CactusLikeProperties {
                    age: Integer0To15::from_index(age.to_index() + 1),
                };
                world
                    .set_block_state(pos, props.to_state_id(block), BlockFlags::NOTIFY_LISTENERS)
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

        // TODO: use tags
        if block == Block::DIRT || block == Block::SAND {
            for direction in BlockDirection::horizontal() {
                if world
                    .get_block(&pos.down().offset(direction.to_offset()))
                    .await
                    .is_ok_and(|b| b == Block::WATER)
                {
                    return true;
                }
            }
        }
        false
    }
}
