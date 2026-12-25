use crate::{
    block::pumpkin_block::PumpkinBlock,
    world::{BlockFlags, World},
};
use pumpkin_data::block::Block;
use pumpkin_macros::pumpkin_block;
use pumpkin_util::math::position::BlockPos;
use std::sync::Arc;

#[pumpkin_block("minecraft:frosted_ice")]
pub struct FrostedIce;

use crate::{
    block::fixtures::{prop, state},
    entity::ai::path::loaded_state,
};
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::{
    block::registry::{get_block_by_state_id, get_light_props_by_state_id},
    chunk::TickPriority,
};

fn around(p: BlockPos) -> [BlockPos; 6] {
    [
        p.up(),
        p.down(),
        p.offset(Vector3::new(1, 0, 0)),
        p.offset(Vector3::new(-1, 0, 0)),
        p.offset(Vector3::new(0, 0, 1)),
        p.offset(Vector3::new(0, 0, -1)),
    ]
}
async fn frozen(w: &World, p: BlockPos) -> Option<u16> {
    let id = loaded_state(w, p).await?;
    (get_block_by_state_id(id)?.id == Block::FROSTED_ICE.id).then_some(id)
}
async fn neighbors(w: &World, p: BlockPos) -> Vec<BlockPos> {
    let mut result = Vec::new();
    for n in around(p) {
        if frozen(w, n).await.is_some() {
            result.push(n);
        }
    }
    result
}
async fn bright(w: &World, p: BlockPos, age: u8) -> bool {
    let threshold = 11 - age;
    let time = w.level_time.lock().await.query_daytime().rem_euclid(24000) as f64;
    let sun = ((time - 6000.) * std::f64::consts::TAU / 24000.).cos();
    let sky = (4. + (sun * 2. + 0.5).clamp(0., 1.) * 11.).round() as u8;
    if sky >= threshold {
        // Read one column under one chunk lock. Transparent blocks can pass sunlight.
        let (key, relative) = p.chunk_and_chunk_relative_position();
        if let Some(chunk) = w.level.try_get_chunk(key).map(|c| c.value().clone()) {
            let chunk = chunk.read().await;
            let mut light = sky;
            for y in p.0.y + 1..=319 {
                let at = pumpkin_world::coordinates::ChunkRelativeBlockCoordinates::from(
                    Vector3::new(relative.x, y, relative.z),
                );
                if let Some(id) = chunk.blocks.get_block(at) {
                    light = light.saturating_sub(get_light_props_by_state_id(id) >> 4);
                    if light < threshold {
                        break;
                    }
                }
            }
            if light >= threshold {
                return true;
            }
        }
    }
    // Trace only paths short enough for a level-15 source to reach this cell.
    // A distance-1 neighbor loses 1 level entering `p`, so require `threshold + 1`.
    let start = threshold.saturating_add(1);
    let mut best = std::collections::HashMap::from([(p, start)]);
    let mut queue = std::collections::VecDeque::from([(p, start)]);
    while let Some((cell, needed)) = queue.pop_front() {
        for n in around(cell) {
            if best.get(&n).is_some_and(|&prev| prev <= needed) {
                continue;
            }
            best.insert(n, needed);
            let Some(id) = loaded_state(w, n).await else {
                continue;
            };
            let packed = get_light_props_by_state_id(id);
            if packed & 15 >= needed {
                return true;
            }
            let next = needed.saturating_add((packed >> 4).max(1));
            if next <= 15 {
                queue.push_back((n, next));
            }
        }
    }
    false
}
async fn schedule(w: &Arc<World>, p: BlockPos) {
    w.schedule_block_tick(
        &Block::FROSTED_ICE,
        p,
        20 + rand::random::<u16>() % 21,
        TickPriority::Normal,
    )
    .await;
}
async fn advance(w: &Arc<World>, p: BlockPos, id: u16, age: u8) -> bool {
    let next = if age >= 3 {
        Block::WATER.default_state_id
    } else {
        state(&Block::FROSTED_ICE, id, &[("age", &(age + 1).to_string())])
    };
    if !w
        .replace_block_state(&p, id, next, BlockFlags::NOTIFY_ALL)
        .await
    {
        return false;
    }
    if age < 3 {
        schedule(w, p).await;
    }
    age >= 3
}
fn age(id: u16) -> u8 {
    prop(&Block::FROSTED_ICE, id, "age")
        .parse::<u8>()
        .unwrap_or(0)
        .min(3)
}
#[async_trait::async_trait]
impl PumpkinBlock for FrostedIce {
    async fn on_scheduled_tick(&self, w: &Arc<World>, _: &Block, p: &BlockPos) {
        if !pumpkin_config::advanced_config()
            .blocks
            .frosted_ice_melt_enabled
        {
            return;
        }
        let Some(id) = frozen(w, *p).await else {
            return;
        };
        let adjacent = neighbors(w, *p).await;
        if (adjacent.len() >= 4 && rand::random::<u32>() % 3 != 0) || !bright(w, *p, age(id)).await
        {
            schedule(w, *p).await;
            return;
        }
        if advance(w, *p, id, age(id)).await {
            for n in adjacent {
                if let Some(id) = frozen(w, n).await {
                    advance(w, n, id, age(id)).await;
                }
            }
        }
    }
    async fn on_neighbor_update(
        &self,
        w: &Arc<World>,
        _: &Block,
        p: &BlockPos,
        source: &Block,
        _: bool,
    ) {
        if pumpkin_config::advanced_config()
            .blocks
            .frosted_ice_melt_enabled
            && source.id == Block::FROSTED_ICE.id
            && let Some(id) = frozen(w, *p).await
            && neighbors(w, *p).await.len() < 2
        {
            advance(w, *p, id, 3).await;
        }
    }
}
