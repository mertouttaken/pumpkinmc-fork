use std::sync::Arc;

use crate::block::pumpkin_block::PumpkinBlock;
use crate::block::registry::BlockActionResult;
use crate::entity::player::Player;
use crate::server::Server;
use crate::world::{BlockFlags, World};
use async_trait::async_trait;
use pumpkin_data::block::{Block, BlockProperties, BlockState, Boolean, JukeboxLikeProperties};
use pumpkin_data::item::Item;
use pumpkin_macros::pumpkin_block;
use pumpkin_util::math::position::BlockPos;

#[pumpkin_block("minecraft:jukebox")]
pub struct JukeboxBlock;

impl JukeboxBlock {
    pub(crate) async fn use_stack(
        &self,
        block: &Block,
        location: BlockPos,
        stack: &pumpkin_world::item::ItemStack,
        world: &Arc<World>,
        player: &Player,
    ) -> BlockActionResult {
        if self.has_record(block, location, world).await {
            self.stop_music(block, location, world).await;
            return BlockActionResult::Consume;
        }
        let Some(jukebox_song) = crate::entity::components::song(stack) else {
            return BlockActionResult::Continue;
        };
        //TODO: Update block nbt

        self.set_record(true, block, location, world).await;
        world.play_record(jukebox_song as i32, location).await;
        let (chunk, _) = location.chunk_and_chunk_relative_position();
        if world
            .section_biome_id(chunk, (location.0.y.div_euclid(16) + 4) as usize, location)
            .await
            .and_then(|id| pumpkin_registry::SYNCED_REGISTRIES.biome_name(id))
            .is_some_and(|n| n.trim_start_matches("minecraft:") == "meadow")
        {
            player
                .grant_action("minecraft:adventure/play_jukebox_in_meadows")
                .await;
        }

        BlockActionResult::Consume
    }

    async fn has_record(&self, block: &Block, location: BlockPos, world: &World) -> bool {
        let Ok((cur, state)) = world.get_block_and_block_state(&location).await else {
            return false;
        };
        if cur.id != block.id {
            return false;
        }
        JukeboxLikeProperties::from_state_id(state.id, block).has_record == Boolean::True
    }

    async fn set_record(
        &self,
        has_record: bool,
        block: &Block,
        location: BlockPos,
        world: &Arc<World>,
    ) {
        let Ok((cur, state)) = world.get_block_and_block_state(&location).await else {
            return;
        };
        if cur.id != block.id {
            return;
        }
        let new_state = JukeboxLikeProperties {
            has_record: if has_record {
                Boolean::True
            } else {
                Boolean::False
            },
        };
        world
            .replace_block_state(
                &location,
                state.id,
                new_state.to_state_id(block),
                BlockFlags::NOTIFY_ALL,
            )
            .await;
    }

    async fn stop_music(&self, block: &Block, location: BlockPos, world: &Arc<World>) {
        self.set_record(false, block, location, world).await;
        world.stop_record(location).await;
    }
}

#[async_trait]
impl PumpkinBlock for JukeboxBlock {
    async fn normal_use(
        &self,
        block: &Block,
        _player: &Player,
        location: BlockPos,
        _server: &Server,
        world: &Arc<World>,
    ) {
        // For now just stop the music at this position
        self.stop_music(block, location, world).await;
    }

    async fn use_with_item(
        &self,
        block: &Block,
        _player: &Player,
        location: BlockPos,
        item: &Item,
        _server: &Server,
        world: &Arc<World>,
    ) -> BlockActionResult {
        self.use_stack(
            block,
            location,
            &pumpkin_world::item::ItemStack::new(1, item.clone()),
            world,
            _player,
        )
        .await
    }

    async fn broken(
        &self,
        _block: &Block,
        _player: &Player,
        location: BlockPos,
        _server: &Server,
        world: Arc<World>,
        _state: BlockState,
    ) {
        // For now just stop the music at this position
        world.stop_record(location).await;
    }
}
