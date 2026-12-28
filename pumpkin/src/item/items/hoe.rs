use crate::entity::player::Player;
use crate::item::pumpkin_item::{ItemMetadata, PumpkinItem};
use crate::server::Server;
use crate::world::BlockFlags;
use async_trait::async_trait;
use pumpkin_data::block::Block;
use pumpkin_data::item::Item;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::block::BlockDirection;
pub struct HoeItem;

impl ItemMetadata for HoeItem {
    const IDS: &'static [u16] = &[
        Item::WOODEN_HOE.id,
        Item::STONE_HOE.id,
        Item::IRON_HOE.id,
        Item::GOLDEN_HOE.id,
        Item::DIAMOND_HOE.id,
        Item::NETHERITE_HOE.id,
    ];
}

#[async_trait]
impl PumpkinItem for HoeItem {
    async fn use_on_block(
        &self,
        item: &Item,
        player: &Player,
        location: BlockPos,
        face: &BlockDirection,
        block: &Block,
        server: &Server,
    ) {
        self.try_use_on_block(item, player, location, face, block, server)
            .await;
    }

    async fn try_use_on_block(
        &self,
        _item: &Item,
        player: &Player,
        location: BlockPos,
        face: &BlockDirection,
        block: &Block,
        _server: &Server,
    ) -> bool {
        if !matches!(
            player.gamemode.load(),
            pumpkin_util::GameMode::Survival | pumpkin_util::GameMode::Creative
        ) {
            return false;
        }
        let next = match block.name {
            "grass_block" | "dirt_path" | "dirt" => Block::FARMLAND,
            "coarse_dirt" | "rooted_dirt" => Block::DIRT,
            _ => return false,
        };
        let world = player.world().await;
        if !world.worldborder.lock().await.contains_block(&location) {
            return false;
        }
        let Some(old) = crate::entity::ai::path::loaded_state(&world, location).await else {
            return false;
        };
        if !Block::from_state_id(old).is_some_and(|b| b.id == block.id) {
            return false;
        }
        let mut observed = std::collections::HashMap::from([(location, old)]);
        if block.id != Block::ROOTED_DIRT.id {
            if face == &BlockDirection::Down {
                return false;
            }
            let Some(above) = crate::entity::ai::path::loaded_state(&world, location.up()).await
            else {
                return false;
            };
            if !pumpkin_world::block::registry::get_state_by_state_id(above).is_some_and(|s| s.air)
            {
                return false;
            }
            observed.insert(location.up(), above);
        }
        if !world
            .commit_block_group(
                &observed,
                &[(location, next.default_state_id)],
                BlockFlags::NOTIFY_ALL,
            )
            .await
        {
            return false;
        }
        if block.id == Block::ROOTED_DIRT.id {
            crate::block::drop_stack(
                &world,
                &location,
                pumpkin_world::item::ItemStack::new(1, Item::HANGING_ROOTS),
            )
            .await;
        }
        true
    }
}
