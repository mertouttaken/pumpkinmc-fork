use std::sync::Arc;

use async_trait::async_trait;
use pumpkin_data::block::Block;
use pumpkin_data::block::BlockProperties;
use pumpkin_data::block::HorizontalFacing;
use pumpkin_data::tag::RegistryKey;
use pumpkin_data::tag::get_tag_values;
use pumpkin_protocol::server::play::SUseItemOn;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::block::BlockDirection;

use crate::block::pumpkin_block::{BlockMetadata, PumpkinBlock};
use crate::block::registry::BlockActionResult;
use crate::block::registry::BlockRegistry;
use crate::entity::player::Player;
use crate::server::Server;
use crate::world::BlockFlags;
use crate::world::World;
use pumpkin_data::item::Item;

type FenceGateProperties = pumpkin_data::block::OakFenceGateLikeProperties;

async fn toggle_fence_gate(world: &Arc<World>, pos: &BlockPos, player: &Player, expected: &Block) {
    let Ok((block, state)) = world.get_block_and_block_state(pos).await else {
        return;
    };
    if block.id != expected.id {
        return;
    }
    let mut gate = FenceGateProperties::from_state_id(state.id, &block);
    let look = player.get_player_direction();
    if !gate.open.to_bool() && gate.facing == look.opposite() {
        gate.facing = look;
    }
    gate.open = gate.open.flip();
    world
        .replace_block_state(
            pos,
            state.id,
            gate.to_state_id(&block),
            BlockFlags::NOTIFY_LISTENERS,
        )
        .await;
}

pub fn register_fence_gate_blocks(manager: &mut BlockRegistry) {
    let tag_values: &'static [&'static str] =
        get_tag_values(RegistryKey::Block, "c:fence_gates").unwrap();

    for block in tag_values {
        pub struct FenceGateBlock {
            id: &'static str,
        }
        impl BlockMetadata for FenceGateBlock {
            fn namespace(&self) -> &'static str {
                "minecraft"
            }

            fn id(&self) -> &'static str {
                self.id
            }
        }

        #[async_trait]
        impl PumpkinBlock for FenceGateBlock {
            async fn on_place(
                &self,
                _server: &Server,
                _world: &World,
                block: &Block,
                _face: &BlockDirection,
                _block_pos: &BlockPos,
                _use_item_on: &SUseItemOn,
                player_direction: &HorizontalFacing,
                _other: bool,
            ) -> u16 {
                let mut fence_gate_props = FenceGateProperties::default(block);
                fence_gate_props.facing = *player_direction;
                fence_gate_props.to_state_id(block)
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
                if !direction.is_horizontal() {
                    return state;
                }
                crate::block::fixtures::direction::connected(world, block, state, *pos).await
            }

            async fn use_with_item(
                &self,
                block: &Block,
                player: &Player,
                location: BlockPos,
                _item: &Item,
                _server: &Server,
                world: &Arc<World>,
            ) -> BlockActionResult {
                toggle_fence_gate(world, &location, player, block).await;
                BlockActionResult::Consume
            }

            async fn normal_use(
                &self,
                block: &Block,
                player: &Player,
                location: BlockPos,
                _server: &Server,
                world: &Arc<World>,
            ) {
                toggle_fence_gate(world, &location, player, block).await;
            }
        }

        manager.register(FenceGateBlock { id: block });
    }
}
