use std::sync::Arc;

use async_trait::async_trait;
use pumpkin_data::{
    block::{Block, BlockState},
    item::Item,
};
use pumpkin_macros::pumpkin_block;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::{block::BlockDirection, chunk::TickPriority};

use crate::{
    block::{
        fixtures::{prop, state},
        pumpkin_block::PumpkinBlock,
        registry::BlockActionResult,
    },
    entity::player::Player,
    server::Server,
    world::{BlockFlags, World},
};

#[pumpkin_block("minecraft:daylight_detector")]
pub struct DaylightDetectorBlock;

async fn compute_power(world: &World, pos: &BlockPos, inverted: bool) -> u8 {
    let raw_sky = crate::block::blocks::frosted_ice::raw_sky_light(world, *pos).await;
    let darken = crate::block::blocks::frosted_ice::sky_darken(world).await;
    let effective = raw_sky.saturating_sub(darken);
    if inverted {
        15u8.saturating_sub(effective)
    } else {
        // A normal detector follows the sun angle. Inverted detectors use darkness directly.
        let day = world
            .level_time
            .lock()
            .await
            .query_daytime()
            .rem_euclid(24000) as f64;
        let phase = (day / 24000.0 - 0.25).rem_euclid(1.0);
        let angle = (phase * 2.0 + 0.5 - (phase * std::f64::consts::PI).cos() * 0.5) / 3.0;
        let arc = angle.min(1.0 - angle) * 0.8 * std::f64::consts::TAU;
        (f64::from(effective) * arc.cos().max(0.)).round() as u8
    }
}

async fn refresh_detector(world: &Arc<World>, block: &Block, pos: &BlockPos) {
    if !pumpkin_config::advanced_config()
        .redstone
        .daylight_detector_enabled
    {
        return;
    }
    let Ok((cur_block, cur_state)) = world.get_block_and_block_state(pos).await else {
        return;
    };
    if cur_block.id != block.id {
        return;
    }
    let inverted = prop(&cur_block, cur_state.id, "inverted") == "true";
    let old_power = prop(&cur_block, cur_state.id, "power")
        .parse::<u8>()
        .unwrap_or(0);
    let new_power = compute_power(world, pos, inverted).await;
    if new_power != old_power {
        let next = state(
            &cur_block,
            cur_state.id,
            &[("power", &new_power.to_string())],
        );
        world
            .replace_block_state(pos, cur_state.id, next, BlockFlags::NOTIFY_ALL)
            .await;
    }
}

pub(crate) async fn toggle_inverted(world: &Arc<World>, block: &Block, pos: BlockPos) {
    if !pumpkin_config::advanced_config()
        .redstone
        .daylight_detector_enabled
    {
        return;
    }
    let Ok((current, cur)) = world.get_block_and_block_state(&pos).await else {
        return;
    };
    if current.id != block.id {
        return;
    };
    let inverted = prop(block, cur.id, "inverted") == "true";
    let next_inv = !inverted;
    let new_power = compute_power(world, &pos, next_inv).await;
    let next = state(
        block,
        cur.id,
        &[
            ("inverted", if next_inv { "true" } else { "false" }),
            ("power", &new_power.to_string()),
        ],
    );
    if !world
        .replace_block_state(&pos, cur.id, next, BlockFlags::NOTIFY_ALL)
        .await
    {
        return;
    }
    if !world.is_block_tick_scheduled(&pos, block).await {
        world
            .schedule_block_tick(block, pos, 20, TickPriority::Low)
            .await;
    }
}

#[async_trait]
impl PumpkinBlock for DaylightDetectorBlock {
    async fn placed(
        &self,
        world: &Arc<World>,
        block: &Block,
        _state_id: u16,
        pos: &BlockPos,
        _old_state_id: u16,
        _notify: bool,
    ) {
        refresh_detector(world, block, pos).await;
        world
            .level
            .set_unique_block_tick(block.id, *pos, Some(20), TickPriority::Low)
            .await;
    }

    async fn on_scheduled_tick(&self, world: &Arc<World>, block: &Block, pos: &BlockPos) {
        if !pumpkin_config::advanced_config()
            .redstone
            .daylight_detector_enabled
        {
            return;
        }
        refresh_detector(world, block, pos).await;
        if world.get_block(pos).await.is_ok_and(|b| b.id == block.id) {
            world
                .level
                .set_unique_block_tick(block.id, *pos, Some(20), TickPriority::Low)
                .await;
        }
    }

    async fn normal_use(
        &self,
        block: &Block,
        _player: &Player,
        location: BlockPos,
        _server: &Server,
        world: &Arc<World>,
    ) {
        toggle_inverted(world, block, location).await;
    }

    async fn use_with_item(
        &self,
        block: &Block,
        _player: &Player,
        location: BlockPos,
        _item: &Item,
        _server: &Server,
        world: &Arc<World>,
    ) -> BlockActionResult {
        toggle_inverted(world, block, location).await;
        BlockActionResult::Consume
    }

    fn can_emit_redstone_power(&self) -> bool {
        true
    }

    async fn get_weak_redstone_power(
        &self,
        block: &Block,
        _world: &World,
        _pos: &BlockPos,
        state: &BlockState,
        _direction: &BlockDirection,
    ) -> u8 {
        if !pumpkin_config::advanced_config()
            .redstone
            .daylight_detector_enabled
        {
            return 0;
        }
        prop(block, state.id, "power").parse::<u8>().unwrap_or(0)
    }

    async fn emits_redstone_power(
        &self,
        _block: &Block,
        _state: &BlockState,
        _direction: &BlockDirection,
    ) -> bool {
        true
    }
}
