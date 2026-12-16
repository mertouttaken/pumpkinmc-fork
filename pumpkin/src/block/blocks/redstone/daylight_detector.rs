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

async fn has_sky_access(world: &World, pos: &BlockPos) -> bool {
    for y in (pos.0.y + 1)..320 {
        let check = BlockPos::new(pos.0.x, y, pos.0.z);
        match world.get_block_state(&check).await {
            Ok(s) if s.air || !s.is_solid => continue,
            Ok(_) => return false,
            Err(_) => return false,
        }
    }
    true
}

async fn compute_power(world: &World, pos: &BlockPos, inverted: bool) -> u8 {
    if !has_sky_access(world, pos).await {
        return if inverted { 15 } else { 0 };
    }
    let time = world.level_time.lock().await.time_of_day.rem_euclid(24_000) as f64;
    // Vanilla celestial angle: 0 at noon (6000), PI at midnight (18000).
    let angle = ((time - 6000.0) / 24_000.0) * std::f64::consts::TAU;
    let sun = angle.cos();
    let (raining, thundering) = {
        let w = world.weather.lock().await;
        (w.raining, w.thundering)
    };
    let weather_penalty = if thundering {
        4.0
    } else if raining {
        2.0
    } else {
        0.0
    };
    let raw = if inverted {
        let night_sky = (15.0 - ((sun + 1.0) * 7.5)).clamp(0.0, 15.0);
        night_sky.round() as u8
    } else {
        let day_sky = (((sun + 0.25) / 1.25) * 15.0 - weather_penalty).clamp(0.0, 15.0);
        day_sky.round() as u8
    };
    raw.min(15)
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
            .set_block_state(pos, next, BlockFlags::NOTIFY_ALL)
            .await;
    }
}

async fn toggle_inverted(world: &Arc<World>, block: &Block, pos: BlockPos) {
    let Ok(cur) = world.get_block_state(&pos).await else {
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
    world
        .set_block_state(&pos, next, BlockFlags::NOTIFY_ALL)
        .await;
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
            .schedule_block_tick(block, *pos, 20, TickPriority::Low)
            .await;
    }

    async fn on_scheduled_tick(&self, world: &Arc<World>, block: &Block, pos: &BlockPos) {
        refresh_detector(world, block, pos).await;
        if world.get_block(pos).await.is_ok_and(|b| b.id == block.id) {
            world
                .schedule_block_tick(block, *pos, 20, TickPriority::Low)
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
