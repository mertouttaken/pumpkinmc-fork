use async_trait::async_trait;
use pumpkin_data::block::Block;
use pumpkin_data::block::BlockProperties;
use pumpkin_data::block::BlockState;
use pumpkin_data::block::DoorHinge;
use pumpkin_data::block::DoubleBlockHalf;
use pumpkin_data::block::HorizontalFacing;
use pumpkin_data::tag::RegistryKey;
use pumpkin_data::tag::get_tag_values;
use pumpkin_util::GameMode;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::block::BlockDirection;
use std::sync::Arc;

use crate::block::pumpkin_block::{BlockMetadata, PumpkinBlock};
use crate::block::registry::BlockActionResult;
use crate::block::registry::BlockRegistry;
use crate::entity::player::Player;
use crate::world::BlockFlags;
use pumpkin_data::item::Item;
use pumpkin_protocol::server::play::SUseItemOn;

use crate::server::Server;
use crate::world::World;

type DoorProperties = pumpkin_data::block::OakDoorLikeProperties;

async fn toggle_door(world: &Arc<World>, pos: BlockPos, expected: &Block, player: &Player) {
    use pumpkin_data::sound::{Sound, SoundCategory};
    use pumpkin_protocol::client::play::CBlockUpdate;

    let Ok((block, state)) = world.get_block_and_block_state(&pos).await else {
        return;
    };
    if block.id != expected.id {
        return;
    }
    let props = DoorProperties::from_state_id(state.id, &block);
    let (lower, upper) = match props.half {
        DoubleBlockHalf::Lower => (pos, pos.up()),
        DoubleBlockHalf::Upper => (pos.down(), pos),
    };
    let other = if pos == lower { upper } else { lower };
    let Ok((mate, old)) = world.get_block_and_block_state(&other).await else {
        return;
    };
    if mate.id != block.id {
        return;
    }
    let mate_props = DoorProperties::from_state_id(old.id, &block);
    if mate_props.half == props.half {
        return;
    }
    // The lower half owns facing, hinge, power and open state.
    let mut door = if pos == lower { props } else { mate_props };
    door.open = door.open.flip();
    let open = door.open.to_bool();
    let bottom = door.to_state_id(&block);
    door.half = DoubleBlockHalf::Upper;
    let top = door.to_state_id(&block);
    let observed = std::collections::HashMap::from([(pos, state.id), (other, old.id)]);
    let changes = [(lower, bottom), (upper, top)];
    if !world
        .commit_block_group(
            &observed,
            &changes,
            BlockFlags::NOTIFY_LISTENERS | BlockFlags::SKIP_BLOCK_ADDED_CALLBACK,
        )
        .await
    {
        return;
    }
    // The ordinary broadcast is batched on the next world tick. Send the
    // clicking client both states before its prediction is acknowledged.
    for (at, id) in changes {
        player
            .client
            .enqueue_packet(&CBlockUpdate::new(at, i32::from(id).into()))
            .await;
    }
    let (opening, closing) = match block.name {
        "bamboo_door" => (
            Sound::BlockBambooWoodDoorOpen,
            Sound::BlockBambooWoodDoorClose,
        ),
        "cherry_door" => (
            Sound::BlockCherryWoodDoorOpen,
            Sound::BlockCherryWoodDoorClose,
        ),
        "crimson_door" | "warped_door" => (
            Sound::BlockNetherWoodDoorOpen,
            Sound::BlockNetherWoodDoorClose,
        ),
        name if name.ends_with("copper_door") => {
            (Sound::BlockCopperDoorOpen, Sound::BlockCopperDoorClose)
        }
        _ => (Sound::BlockWoodenDoorOpen, Sound::BlockWoodenDoorClose),
    };
    world
        .play_block_sound(
            if open { opening } else { closing },
            SoundCategory::Blocks,
            lower,
        )
        .await;
}

fn can_open_door(block: &Block, player: &Player) -> bool {
    if block.id == Block::IRON_DOOR.id || player.gamemode.load() == GameMode::Spectator {
        return false;
    }

    true
}

#[allow(clippy::too_many_lines)]
pub fn register_door_blocks(manager: &mut BlockRegistry) {
    let tag_values = get_tag_values(RegistryKey::Block, "minecraft:doors").unwrap();

    for block in tag_values {
        pub struct DoorBlock {
            id: &'static str,
        }
        impl BlockMetadata for DoorBlock {
            fn namespace(&self) -> &'static str {
                "minecraft"
            }

            fn id(&self) -> &'static str {
                self.id
            }
        }

        #[async_trait]
        impl PumpkinBlock for DoorBlock {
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
                let mut door_props = DoorProperties::default(block);
                door_props.half = DoubleBlockHalf::Lower;
                door_props.facing = *player_direction;
                door_props.hinge = DoorHinge::Left;

                door_props.to_state_id(block)
            }

            async fn can_place_at(&self, world: &World, block_pos: &BlockPos) -> bool {
                if world
                    .get_block_state(&block_pos.offset(BlockDirection::Up.to_offset()))
                    .await
                    .is_ok_and(|state| state.replaceable)
                {
                    return true;
                }
                false
            }

            async fn placed(
                &self,
                world: &Arc<World>,
                block: &Block,
                state_id: u16,
                block_pos: &BlockPos,
                _old_state_id: u16,
                _notify: bool,
            ) {
                let mut door_props = DoorProperties::from_state_id(state_id, block);
                door_props.half = DoubleBlockHalf::Upper;

                world
                    .set_block_state(
                        &block_pos.offset(BlockDirection::Up.to_offset()),
                        door_props.to_state_id(block),
                        BlockFlags::NOTIFY_ALL | BlockFlags::SKIP_BLOCK_ADDED_CALLBACK,
                    )
                    .await;
            }

            async fn broken(
                &self,
                block: &Block,
                _player: &Player,
                location: BlockPos,
                _server: &Server,
                world: Arc<World>,
                state: BlockState,
            ) {
                let door_props = DoorProperties::from_state_id(state.id, block);

                let other_half = match door_props.half {
                    DoubleBlockHalf::Upper => BlockDirection::Down,
                    DoubleBlockHalf::Lower => BlockDirection::Up,
                };

                let other_pos = location.offset(other_half.to_offset());

                if let Ok(other_block) = world.get_block(&other_pos).await {
                    if other_block.id == block.id {
                        world
                            .break_block(&other_pos, None, BlockFlags::NOTIFY_NEIGHBORS)
                            .await;
                    }
                }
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
                if !can_open_door(block, player) {
                    return BlockActionResult::Continue;
                }

                toggle_door(world, location, block, player).await;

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
                if !can_open_door(block, player) {
                    return;
                }

                toggle_door(world, location, block, player).await;
            }
        }

        manager.register(DoorBlock { id: block });
    }
}

pub struct Trapdoor(pub &'static str);
impl BlockMetadata for Trapdoor {
    fn namespace(&self) -> &'static str {
        "minecraft"
    }
    fn id(&self) -> &'static str {
        self.0
    }
}

fn toggle_state(block: &Block, id: u16) -> Option<u16> {
    let mut props = block.properties(id)?.to_props();
    let (_, open) = props.iter_mut().find(|(key, _)| key == "open")?;
    *open = if open == "true" { "false" } else { "true" }.to_owned();
    Some(block.from_properties(props)?.to_state_id(block))
}

#[async_trait]
impl PumpkinBlock for Trapdoor {
    async fn normal_use(
        &self,
        block: &Block,
        player: &Player,
        pos: BlockPos,
        _server: &Server,
        world: &Arc<World>,
    ) {
        if player.gamemode.load() == GameMode::Spectator {
            return;
        }
        if let Ok((current, state)) = world.get_block_and_block_state(&pos).await
            && current.id == block.id
            && let Some(next) = toggle_state(block, state.id)
        {
            world
                .set_block_state(&pos, next, BlockFlags::NOTIFY_ALL)
                .await;
        }
    }
    async fn use_with_item(
        &self,
        block: &Block,
        player: &Player,
        pos: BlockPos,
        _item: &Item,
        server: &Server,
        world: &Arc<World>,
    ) -> BlockActionResult {
        self.normal_use(block, player, pos, server, world).await;
        BlockActionResult::Consume
    }
}
