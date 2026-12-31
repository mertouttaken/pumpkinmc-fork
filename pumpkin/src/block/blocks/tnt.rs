use std::sync::Arc;

use crate::block::pumpkin_block::PumpkinBlock;
use crate::entity::tnt::TNTEntity;
use crate::world::{BlockFlags, World};
use async_trait::async_trait;
use pumpkin_data::block::Block;
use pumpkin_data::entity::EntityType;
use pumpkin_data::sound::SoundCategory;
use pumpkin_macros::pumpkin_block;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use rand::Rng;

use super::redstone::block_receives_redstone_power;

#[pumpkin_block("minecraft:tnt")]
pub struct TNTBlock;

impl TNTBlock {
    pub async fn prime(world: &Arc<World>, location: &BlockPos) -> bool {
        let Ok((block, state)) = world.get_block_and_block_state(location).await else {
            return false;
        };
        if block.id != Block::TNT.id
            || !world
                .replace_block_state(
                    location,
                    state.id,
                    Block::AIR.default_state_id,
                    BlockFlags::NOTIFY_ALL,
                )
                .await
        {
            return false;
        }
        let entity = world.create_entity(location.to_f64(), EntityType::TNT);
        let pos = entity.pos.load();
        let fuse = pumpkin_config::advanced_config()
            .blocks
            .tnt_fuse_ticks
            .max(1);
        let tnt = Arc::new(TNTEntity::new(entity, DEFAULT_POWER, fuse));
        if !world.spawn_entity(tnt.clone()).await {
            world
                .replace_block_state(
                    location,
                    Block::AIR.default_state_id,
                    state.id,
                    BlockFlags::NOTIFY_LISTENERS
                        | BlockFlags::FORCE_STATE
                        | BlockFlags::SKIP_BLOCK_ADDED_CALLBACK,
                )
                .await;
            return false;
        }
        tnt.send_meta_packet().await;
        world
            .play_sound(
                pumpkin_data::sound::Sound::EntityTntPrimed,
                SoundCategory::Blocks,
                &pos,
            )
            .await;
        true
    }
}

const DEFAULT_POWER: f32 = 4.0;

#[async_trait]
impl PumpkinBlock for TNTBlock {
    async fn placed(
        &self,
        world: &Arc<World>,
        _block: &Block,
        _state_id: u16,
        pos: &BlockPos,
        _old_state_id: u16,
        _notify: bool,
    ) {
        if block_receives_redstone_power(world, pos).await {
            Self::prime(world, pos).await;
        }
    }

    async fn on_neighbor_update(
        &self,
        world: &Arc<World>,
        _block: &Block,
        pos: &BlockPos,
        _source_block: &Block,
        _notify: bool,
    ) {
        if block_receives_redstone_power(world, pos).await {
            Self::prime(world, pos).await;
        }
    }

    async fn explode(&self, _block: &Block, world: &Arc<World>, location: BlockPos) {
        let entity = world.create_entity(location.to_f64(), EntityType::TNT);
        let angle = rand::random::<f64>() * std::f64::consts::TAU;
        entity
            .set_velocity(Vector3::new(-angle.sin() * 0.02, 0.2, -angle.cos() * 0.02))
            .await;
        let base_fuse = pumpkin_config::advanced_config()
            .blocks
            .tnt_fuse_ticks
            .max(1);
        let fuse = (rand::thread_rng().gen_range(0..(base_fuse / 4).max(1)) + base_fuse / 8).max(1);
        let tnt = Arc::new(TNTEntity::new(entity, DEFAULT_POWER, fuse));
        if world.spawn_entity(tnt.clone()).await {
            tnt.send_meta_packet().await;
        }
    }

    fn should_drop_items_on_explosion(&self) -> bool {
        false
    }
}
