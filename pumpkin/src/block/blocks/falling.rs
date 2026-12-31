use std::sync::Arc;

use async_trait::async_trait;
use pumpkin_data::{
    block::{Block, BlockState},
    entity::EntityType,
};
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::{block::BlockDirection, chunk::TickPriority};

use crate::{
    block::{
        pumpkin_block::{BlockMetadata, PumpkinBlock},
        registry::BlockRegistry,
    },
    entity::falling_block::FallingBlockEntity,
    world::{BlockFlags, World},
};

const FALLING_BLOCKS: &[&str] = &[
    "sand",
    "red_sand",
    "gravel",
    "dragon_egg",
    "suspicious_sand",
    "suspicious_gravel",
    "white_concrete_powder",
    "orange_concrete_powder",
    "magenta_concrete_powder",
    "light_blue_concrete_powder",
    "yellow_concrete_powder",
    "lime_concrete_powder",
    "pink_concrete_powder",
    "gray_concrete_powder",
    "light_gray_concrete_powder",
    "cyan_concrete_powder",
    "purple_concrete_powder",
    "blue_concrete_powder",
    "brown_concrete_powder",
    "green_concrete_powder",
    "red_concrete_powder",
    "black_concrete_powder",
];

#[must_use]
pub fn can_fall_through(block: &Block, state: &BlockState) -> bool {
    state.air || state.is_liquid || state.replaceable || block.name == "fire"
}

pub async fn schedule_if_unsupported(world: &World, block: &Block, pos: &BlockPos) {
    if !pumpkin_config::advanced_config()
        .world_physics
        .falling_blocks_enabled
        || pos.0.y <= -64
    {
        return;
    }
    if world
        .get_block_and_block_state(&pos.down())
        .await
        .is_ok_and(|(b, s)| can_fall_through(&b, &s))
    {
        world
            .schedule_block_tick(block, *pos, 2, TickPriority::Normal)
            .await;
    }
}

pub async fn try_fall(world: &Arc<World>, block: &Block, pos: &BlockPos) {
    if pos.0.y <= -64 {
        return;
    }
    let Ok((current_block, current_state)) = world.get_block_and_block_state(pos).await else {
        return;
    };
    if current_block.id != block.id {
        return;
    }
    if !world
        .get_block_and_block_state(&pos.down())
        .await
        .is_ok_and(|(b, s)| can_fall_through(&b, &s))
    {
        return;
    }
    if !world
        .replace_block_state(
            pos,
            current_state.id,
            Block::AIR.default_state_id,
            BlockFlags::NOTIFY_ALL,
        )
        .await
    {
        return;
    }
    let spawn_pos = pumpkin_util::math::vector3::Vector3::new(
        f64::from(pos.0.x) + 0.5,
        f64::from(pos.0.y),
        f64::from(pos.0.z) + 0.5,
    );
    let entity = world.create_entity(spawn_pos, EntityType::FALLING_BLOCK);
    let falling = Arc::new(FallingBlockEntity::new(
        entity,
        current_state.id,
        current_block.name,
    ));
    if !world.spawn_entity(falling).await {
        world
            .replace_block_state(
                pos,
                Block::AIR.default_state_id,
                current_state.id,
                BlockFlags::NOTIFY_LISTENERS
                    | BlockFlags::FORCE_STATE
                    | BlockFlags::SKIP_BLOCK_ADDED_CALLBACK,
            )
            .await;
    }
}

async fn harden_concrete_powder_if_wet(world: &Arc<World>, block: &Block, pos: &BlockPos) -> bool {
    let Some(prefix) = block.name.strip_suffix("_concrete_powder") else {
        return false;
    };
    for dir in BlockDirection::all() {
        if dir == BlockDirection::Down {
            continue;
        }
        if world
            .get_block(&pos.offset(dir.to_offset()))
            .await
            .is_ok_and(|b| b.id == Block::WATER.id)
        {
            let concrete_name = format!("{prefix}_concrete");
            if let Some(concrete) = Block::from_registry_key(&concrete_name) {
                world
                    .set_block_state(pos, concrete.default_state_id, BlockFlags::NOTIFY_ALL)
                    .await;
                return true;
            }
        }
    }
    false
}

pub struct GravityBlock(&'static str);

impl BlockMetadata for GravityBlock {
    fn namespace(&self) -> &'static str {
        "minecraft"
    }

    fn id(&self) -> &'static str {
        self.0
    }
}

#[async_trait]
impl PumpkinBlock for GravityBlock {
    async fn placed(
        &self,
        world: &Arc<World>,
        block: &Block,
        _state_id: u16,
        block_pos: &BlockPos,
        _old_state_id: u16,
        _notify: bool,
    ) {
        if harden_concrete_powder_if_wet(world, block, block_pos).await {
            return;
        }
        schedule_if_unsupported(world, block, block_pos).await;
    }

    async fn on_neighbor_update(
        &self,
        world: &Arc<World>,
        block: &Block,
        block_pos: &BlockPos,
        _source_block: &Block,
        _notify: bool,
    ) {
        if harden_concrete_powder_if_wet(world, block, block_pos).await {
            return;
        }
        schedule_if_unsupported(world, block, block_pos).await;
    }

    async fn on_scheduled_tick(&self, world: &Arc<World>, block: &Block, block_pos: &BlockPos) {
        if harden_concrete_powder_if_wet(world, block, block_pos).await {
            return;
        }
        try_fall(world, block, block_pos).await;
    }
}

pub fn register_falling_blocks(manager: &mut BlockRegistry) {
    for &id in FALLING_BLOCKS {
        manager.register(GravityBlock(id));
    }
}
