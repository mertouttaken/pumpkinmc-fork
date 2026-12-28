use crate::entity::player::Player;
use crate::server::Server;
use async_trait::async_trait;
use pumpkin_data::block::Block;
use pumpkin_data::item::Item;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::block::BlockDirection;

pub trait ItemMetadata {
    const IDS: &'static [u16];
}

#[async_trait]
pub trait PumpkinItem: Send + Sync {
    async fn normal_use(&self, _block: &Item, _player: &Player) {}
    async fn use_on_block(
        &self,
        _item: &Item,
        _player: &Player,
        _location: BlockPos,
        _face: &BlockDirection,
        _block: &Block,
        _server: &Server,
    ) {
    }

    /// Existing item handlers retain their normal block interaction fallback.
    async fn try_use_on_block(
        &self,
        item: &Item,
        player: &Player,
        location: BlockPos,
        face: &BlockDirection,
        block: &Block,
        server: &Server,
    ) -> bool {
        self.use_on_block(item, player, location, face, block, server)
            .await;
        false
    }

    fn can_mine(&self, _player: &Player) -> bool {
        true
    }
}
