use crate::{
    block::pumpkin_block::PumpkinBlock,
    world::{BlockFlags, World},
};
use pumpkin_data::block::Block;
use pumpkin_macros::pumpkin_block;
use pumpkin_util::math::position::BlockPos;
use std::sync::Arc;

#[pumpkin_block("minecraft:frosted_ice")]
pub struct FrostedIce;
#[async_trait::async_trait]
impl PumpkinBlock for FrostedIce {
    async fn on_scheduled_tick(&self, world: &Arc<World>, _block: &Block, pos: &BlockPos) {
        world
            .replace_block_state(
                pos,
                Block::FROSTED_ICE.default_state_id,
                Block::WATER.default_state_id,
                BlockFlags::NOTIFY_ALL,
            )
            .await;
    }
}
