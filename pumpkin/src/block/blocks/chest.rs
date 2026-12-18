use std::sync::Arc;

use async_trait::async_trait;
use pumpkin_data::block::{Block, BlockState};
use pumpkin_data::item::Item;
use pumpkin_data::{
    screen::WindowType,
    sound::{Sound, SoundCategory},
};
use pumpkin_inventory::{Chest, OpenContainer};
use pumpkin_macros::pumpkin_block;
use pumpkin_protocol::{client::play::CBlockAction, codec::var_int::VarInt};
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::block::registry::get_block;

use crate::world::World;
use crate::{
    block::{pumpkin_block::PumpkinBlock, registry::BlockActionResult},
    entity::player::Player,
    server::Server,
};

#[derive(PartialEq)]
pub enum ChestState {
    IsOpened,
    IsClosed,
}

#[pumpkin_block("minecraft:chest")]
pub struct ChestBlock;

#[async_trait]
impl PumpkinBlock for ChestBlock {
    async fn normal_use(
        &self,
        block: &Block,
        player: &Player,
        _location: BlockPos,
        server: &Server,
        _world: &Arc<World>,
    ) {
        self.open_chest_block(block, player, _location, server)
            .await;
    }

    async fn use_with_item(
        &self,
        block: &Block,
        player: &Player,
        _location: BlockPos,
        _item: &Item,
        server: &Server,
        _world: &Arc<World>,
    ) -> BlockActionResult {
        self.open_chest_block(block, player, _location, server)
            .await;
        BlockActionResult::Consume
    }

    async fn broken(
        &self,
        block: &Block,
        player: &Player,
        location: BlockPos,
        server: &Server,
        _world: Arc<World>,
        _state: BlockState,
    ) {
        let _ = (block, player, location, server); // The world splits the inventory when the state is removed.
    }
    async fn close(
        &self,
        _block: &Block,
        player: &Player,
        location: BlockPos,
        server: &Server,
        container: &mut OpenContainer,
    ) {
        container.remove_player(player.entity_id());

        self.play_chest_action(container, player, location, server, ChestState::IsClosed)
            .await;
    }
}

impl ChestBlock {
    pub async fn open_chest_block(
        &self,
        block: &Block,
        player: &Player,
        location: BlockPos,
        server: &Server,
    ) {
        // TODO: shouldn't Chest and window type be constrained together to avoid errors?
        super::standard_open_container::<Chest>(
            block,
            player,
            location,
            server,
            WindowType::Generic9x3,
        )
        .await;

        if let Some(container_id) = server.get_container_id(location, block.clone()).await {
            let open_containers = server.open_containers.read().await;
            if let Some(container) = open_containers.get(&u64::from(container_id)) {
                self.play_chest_action(container, player, location, server, ChestState::IsOpened)
                    .await;
            }
        }
    }

    pub async fn play_chest_action(
        &self,
        container: &OpenContainer,
        player: &Player,
        location: BlockPos,
        server: &Server,
        state: ChestState,
    ) {
        let num_players = container.get_number_of_players() as u8;
        if state == ChestState::IsClosed && num_players == 0 {
            player
                .world()
                .await
                .play_block_sound(Sound::BlockChestClose, SoundCategory::Blocks, location)
                .await;
        } else if state == ChestState::IsOpened && num_players == 1 {
            player
                .world()
                .await
                .play_block_sound(Sound::BlockChestOpen, SoundCategory::Blocks, location)
                .await;
        }

        if let Some(e) = get_block("minecraft:chest") {
            server
                .broadcast_packet_all(&CBlockAction::new(
                    location,
                    1,
                    num_players,
                    VarInt(e.id.into()),
                ))
                .await;
        }
    }
}

pub struct StorageBlock(pub &'static str);
impl crate::block::pumpkin_block::BlockMetadata for StorageBlock {
    fn namespace(&self) -> &'static str {
        "minecraft"
    }
    fn id(&self) -> &'static str {
        self.0
    }
}

#[async_trait]
impl PumpkinBlock for StorageBlock {
    async fn normal_use(
        &self,
        block: &Block,
        player: &Player,
        pos: BlockPos,
        server: &Server,
        world: &Arc<World>,
    ) {
        use pumpkin_inventory::{Beacon, BrewingStand, Dispenser, Enchanting};
        match self.0 {
            "dispenser" | "dropper" => {
                return super::standard_open_container::<Dispenser>(
                    block,
                    player,
                    pos,
                    server,
                    WindowType::Generic3x3,
                )
                .await;
            }
            "brewing_stand" => {
                return super::standard_open_container::<BrewingStand>(
                    block,
                    player,
                    pos,
                    server,
                    WindowType::BrewingStand,
                )
                .await;
            }
            "smithing_table" | "cartography_table" => {
                let id = u64::from(server.new_container_id());
                let (view, kind) = if self.0 == "smithing_table" {
                    (
                        OpenContainer::new_empty_container::<pumpkin_inventory::Smithing>(
                            player.entity_id(),
                            Some(pos),
                            Some(block.clone()),
                        ),
                        WindowType::Smithing,
                    )
                } else {
                    (
                        OpenContainer::new_empty_container::<pumpkin_inventory::Cartography>(
                            player.entity_id(),
                            Some(pos),
                            Some(block.clone()),
                        ),
                        WindowType::CartographyTable,
                    )
                };
                server.open_containers.write().await.insert(id, view);
                player.open_container.store(Some(id));
                return player.open_container(server, kind).await;
            }
            "anvil" | "chipped_anvil" | "damaged_anvil" | "grindstone" | "crafter" => {
                let id = u64::from(server.new_container_id());
                let (view, kind) = if self.0 == "crafter" {
                    (
                        OpenContainer::new_empty_container::<pumpkin_inventory::Crafter>(
                            player.entity_id(),
                            Some(pos),
                            Some(block.clone()),
                        ),
                        WindowType::Crafter3x3,
                    )
                } else if self.0 == "grindstone" {
                    (
                        OpenContainer::new_empty_container::<pumpkin_inventory::Grindstone>(
                            player.entity_id(),
                            Some(pos),
                            Some(block.clone()),
                        ),
                        WindowType::Grindstone,
                    )
                } else {
                    (
                        OpenContainer::new_empty_container::<pumpkin_inventory::Anvil>(
                            player.entity_id(),
                            Some(pos),
                            Some(block.clone()),
                        ),
                        WindowType::Anvil,
                    )
                };
                server.open_containers.write().await.insert(id, view);
                player.open_container.store(Some(id));
                return player.open_container(server, kind).await;
            }
            "enchanting_table" | "beacon" => {
                let id = u64::from(server.new_container_id());
                let (view, kind) = if self.0 == "beacon" {
                    (
                        OpenContainer::new_empty_container::<Beacon>(
                            player.entity_id(),
                            Some(pos),
                            Some(block.clone()),
                        ),
                        WindowType::Beacon,
                    )
                } else {
                    (
                        OpenContainer::new_empty_container::<Enchanting>(
                            player.entity_id(),
                            Some(pos),
                            Some(block.clone()),
                        ),
                        WindowType::Enchantment,
                    )
                };
                server.open_containers.write().await.insert(id, view);
                player.open_container.store(Some(id));
                return player.open_container(server, kind).await;
            }
            _ => {}
        }
        if block.id == Block::BARREL.id {
            super::standard_open_container::<Chest>(
                block,
                player,
                pos,
                server,
                WindowType::Generic9x3,
            )
            .await;
            world
                .play_block_sound(Sound::BlockBarrelOpen, SoundCategory::Blocks, pos)
                .await;
        } else {
            let id = u64::from(server.new_container_id());
            let view = OpenContainer::personal(
                player.entity_id(),
                player.ender_chest.clone(),
                pos,
                block.clone(),
            );
            server.open_containers.write().await.insert(id, view);
            player.open_container.store(Some(id));
            player.open_container(server, WindowType::Generic9x3).await;
            world
                .play_block_sound(Sound::BlockEnderChestOpen, SoundCategory::Blocks, pos)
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
    async fn broken(
        &self,
        block: &Block,
        player: &Player,
        pos: BlockPos,
        server: &Server,
        _world: Arc<World>,
        _state: BlockState,
    ) {
        if matches!(
            block.name,
            "anvil"
                | "chipped_anvil"
                | "damaged_anvil"
                | "grindstone"
                | "beacon"
                | "crafter"
                | "smithing_table"
                | "cartography_table"
                | "enchanting_table"
        ) {
            super::close_workstations(block, player, pos, server).await;
            return;
        }
        if matches!(
            block.name,
            "barrel" | "dispenser" | "dropper" | "brewing_stand"
        ) {
            if let Some(id) = server.get_container_id(pos, block.clone()).await {
                let container = server.open_containers.write().await.remove(&u64::from(id));
                if let Some(container) = container {
                    super::close_all_in_container(player, &container).await;
                    for stack in container.snapshot_slots().await.into_iter().flatten() {
                        player.drop_inventory_stack(stack).await;
                    }
                }
            }
        }
    }

    async fn placed(
        &self,
        world: &Arc<World>,
        block: &Block,
        _state_id: u16,
        block_pos: &BlockPos,
        _old_state_id: u16,
        _notify: bool,
    ) {
        if matches!(block.name, "anvil" | "chipped_anvil" | "damaged_anvil") {
            super::falling::schedule_if_unsupported(world, block, block_pos).await;
        }
    }

    async fn on_neighbor_update(
        &self,
        world: &Arc<World>,
        block: &Block,
        block_pos: &BlockPos,
        _source_block: &Block,
        _notify: bool,
    ) {
        if matches!(block.name, "anvil" | "chipped_anvil" | "damaged_anvil") {
            super::falling::schedule_if_unsupported(world, block, block_pos).await;
        }
    }

    async fn on_scheduled_tick(&self, world: &Arc<World>, block: &Block, block_pos: &BlockPos) {
        if matches!(block.name, "anvil" | "chipped_anvil" | "damaged_anvil") {
            super::falling::try_fall(world, block, block_pos).await;
        }
    }
}
