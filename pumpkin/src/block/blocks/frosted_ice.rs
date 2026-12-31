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

#[pumpkin_block("minecraft:ice")]
pub struct IceBlock;

#[pumpkin_block("minecraft:snow")]
pub struct SnowLayerBlock;

use crate::{
    block::fixtures::{prop, state},
    entity::ai::path::loaded_state,
};
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::{
    block::registry::{
        LIGHT_FACE_NEG_X, LIGHT_FACE_NEG_Y, LIGHT_FACE_NEG_Z, LIGHT_FACE_POS_X, LIGHT_FACE_POS_Y,
        LIGHT_FACE_POS_Z, get_block_by_state_id, get_face_occlusion_by_state_id,
        get_light_props_by_state_id,
    },
    chunk::{SubchunkRef, TickPriority},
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
async fn neighbors(w: &World, p: BlockPos) -> Option<Vec<BlockPos>> {
    let mut result = Vec::new();
    for n in around(p) {
        if !(-64..320).contains(&n.0.y) {
            continue;
        }
        let id = loaded_state(w, n).await?;
        if get_block_by_state_id(id)?.id == Block::FROSTED_ICE.id {
            result.push(n);
        }
    }
    Some(result)
}
pub(crate) async fn sky_darken(w: &World) -> u8 {
    let time = w.level_time.lock().await.query_daytime().rem_euclid(24000) as f64;
    let (raining, thundering) = {
        let weather = w.weather.lock().await;
        (weather.raining, weather.thundering)
    };
    let sun = ((time - 6000.) * std::f64::consts::TAU / 24000.).cos();
    let mut sky = 4. + (sun * 2. + 0.5).clamp(0., 1.) * 11.;
    if thundering {
        sky = 4. + (sky - 4.) * (6. / 11.);
    } else if raining {
        sky = 4. + (sky - 4.) * (8. / 11.);
    }
    15u8.saturating_sub(sky.round().clamp(0., 15.) as u8)
}

// A light source is at most 14 cells away. Copy one narrow vertical slice per
// visited column, without keeping chunk guards across another lock acquisition.
struct Column {
    light: [u8; 29],
    sky: [u8; 29],
    faces: [u8; 29],
}

async fn column(w: &World, p: BlockPos, base: i32, sky: bool, reach: i32) -> Option<Column> {
    let (key, rel) = p.chunk_and_chunk_relative_position();
    let chunk = w.level.try_get_chunk(key)?.value().clone();
    let chunk = chunk.read().await;
    let mut result = Column {
        light: [0; 29],
        sky: [0; 29],
        faces: [0; 29],
    };
    let high = (base + 14 + reach).min(319);
    let low = (base + 14 - reach).max(-64);
    let mut sunlight = if sky { 15u8 } else { 0 };
    let top = if sky { 319 } else { high };
    // Subchunk storage is YZX, with the same X/Z offset in each layer.
    let xz = (rel.z * 16 + rel.x) as usize;
    let properties = |id| {
        (
            get_light_props_by_state_id(id),
            get_face_occlusion_by_state_id(id),
        )
    };
    for section in ((low + 64) / 16..=(top + 64) / 16).rev() {
        let floor = section * 16 - 64;
        let end = (floor + 15).min(top);
        let start = floor.max(low);
        if start > high && sunlight == 0 {
            continue;
        }
        let section_data = chunk.blocks.subchunk(section as usize);
        let uniform = match section_data {
            SubchunkRef::Homogeneous(0) => Some((0, 0)),
            SubchunkRef::Homogeneous(id) => Some(properties(id)),
            SubchunkRef::Heterogeneous(_) => None,
        };
        if start > high && uniform == Some((0, 0)) {
            if sunlight < 15 {
                sunlight = sunlight.saturating_sub((end - start + 1) as u8);
            }
            continue;
        }
        for y in (start..=end).rev() {
            if y > high && sunlight == 0 {
                continue;
            }
            let (packed, face) = match section_data {
                SubchunkRef::Heterogeneous(blocks) => {
                    properties(blocks[(y - floor) as usize * 256 + xz])
                }
                SubchunkRef::Homogeneous(_) => uniform.unwrap_or_default(),
            };
            let opacity = packed >> 4;
            if face & LIGHT_FACE_POS_Y != 0 {
                sunlight = 0;
            } else if opacity > 0 || sunlight < 15 {
                sunlight = sunlight.saturating_sub(opacity.max(1));
            }
            if y <= high {
                let index = (y - base) as usize;
                result.light[index] = packed;
                result.sky[index] = sunlight;
                result.faces[index] = face;
            }
            if face & LIGHT_FACE_NEG_Y != 0 {
                sunlight = 0;
            }
        }
    }
    Some(result)
}

// Return the best level, stopping early when the caller only needs a threshold.
// Costs include attenuation on entry to the target, never at the source.
async fn search(w: &World, p: BlockPos, goal: u8, block: bool, darken: u8) -> u8 {
    if !(-64..320).contains(&p.0.y) || goal > 15 {
        return 0;
    }
    let base = p.0.y - 14;
    let sky = darken + goal <= 15;
    if !sky && !block {
        return 0;
    }
    let reach = i32::from(15 - goal.max(1));
    let Some(center) = column(w, p, base, sky, reach).await else {
        return 0;
    };
    let level = |col: &Column, i: usize| {
        let emission = if block { col.light[i] & 15 } else { 0 };
        emission.max(col.sky[i].saturating_sub(darken))
    };
    let mut best = level(&center, 14);
    let start = (center.light[14] >> 4).max(1);
    let minimum = goal.max(best + 1);
    if goal != 0 && best >= goal || start + minimum > 15 {
        return best;
    }
    let radius = i32::from(15 - minimum);
    // Each step costs at least one, so only the Manhattan diamond is reachable.
    // Row dx has 2 * (radius - |dx|) + 1 cells. Adjacent row centers
    // are separated by the sum of their half-widths plus one.
    let middle = radius * (radius + 1);
    let count = (2 * middle + 1) as usize;
    let index = |n: BlockPos| {
        let dx = n.0.x - p.0.x;
        let dz = n.0.z - p.0.z;
        debug_assert!(dx.abs() + dz.abs() <= radius);
        (middle + dx * (2 * radius + 1 - dx.abs()) + dz) as usize
    };
    let mut columns = Vec::with_capacity(count);
    columns.resize_with(count, || None);
    columns[index(p)] = Some(Some(center));
    let mut costs = vec![[u8::MAX; 29]; count];
    costs[index(p)][14] = 0;
    let mut queue = std::collections::VecDeque::from([(p, start)]);
    while let Some((cell, cost)) = queue.pop_front() {
        if cost + goal.max(best + 1) > 15 {
            continue;
        }
        let cell_face = columns[index(cell)]
            .as_ref()
            .and_then(|c| c.as_ref())
            .map_or(0, |c| c.faces[(cell.0.y - base) as usize]);
        for (n, enter_cell_bit, exit_n_bit) in [
            (cell.up(), LIGHT_FACE_POS_Y, LIGHT_FACE_NEG_Y),
            (cell.down(), LIGHT_FACE_NEG_Y, LIGHT_FACE_POS_Y),
            (
                cell.offset(Vector3::new(1, 0, 0)),
                LIGHT_FACE_POS_X,
                LIGHT_FACE_NEG_X,
            ),
            (
                cell.offset(Vector3::new(-1, 0, 0)),
                LIGHT_FACE_NEG_X,
                LIGHT_FACE_POS_X,
            ),
            (
                cell.offset(Vector3::new(0, 0, 1)),
                LIGHT_FACE_POS_Z,
                LIGHT_FACE_NEG_Z,
            ),
            (
                cell.offset(Vector3::new(0, 0, -1)),
                LIGHT_FACE_NEG_Z,
                LIGHT_FACE_POS_Z,
            ),
        ] {
            if !(-64..320).contains(&n.0.y) || (cell_face & enter_cell_bit != 0) {
                continue;
            }
            let xz = index(n);
            let y = (n.0.y - base) as usize;
            if costs[xz][y] <= cost {
                continue;
            }
            if columns[xz].is_none() {
                columns[xz] = Some(
                    column(
                        w,
                        n,
                        base,
                        sky,
                        reach - (n.0.x - p.0.x).abs() - (n.0.z - p.0.z).abs(),
                    )
                    .await,
                );
            }
            let Some(Some(col)) = &columns[xz] else {
                costs[xz][y] = cost;
                continue;
            };
            if col.faces[y] & exit_n_bit != 0 {
                continue;
            }
            costs[xz][y] = cost;
            best = best.max(level(col, y).saturating_sub(cost));
            if goal != 0 && best >= goal {
                return best;
            }
            let next = cost + (col.light[y] >> 4).max(1);
            if next + goal.max(best + 1) <= 15 {
                queue.push_back((n, next));
            }
        }
    }
    best
}

pub(crate) async fn raw_sky_light(w: &World, p: BlockPos) -> u8 {
    search(w, p, 0, false, 0).await
}

pub(crate) async fn block_light_at_least(w: &World, p: BlockPos, threshold: u8) -> bool {
    threshold == 0 || search(w, p, threshold, true, 15).await >= threshold
}

pub(crate) async fn sky_light_at_least(w: &World, p: BlockPos, threshold: u8) -> bool {
    threshold == 0 || search(w, p, threshold, false, sky_darken(w).await).await >= threshold
}

pub(crate) async fn light_at_least(w: &World, p: BlockPos, threshold: u8) -> bool {
    threshold == 0 || search(w, p, threshold, true, sky_darken(w).await).await >= threshold
}

async fn schedule(w: &Arc<World>, p: BlockPos) {
    w.level
        .set_unique_block_tick(
            Block::FROSTED_ICE.id,
            p,
            Some(20 + rand::random::<u16>() % 21),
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
    fn has_random_tick(&self) -> bool {
        true
    }
    async fn random_tick(&self, b: &Block, w: &Arc<World>, p: &BlockPos) {
        self.on_scheduled_tick(w, b, p).await;
    }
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
        let Some(adjacent) = neighbors(w, *p).await else {
            schedule(w, *p).await;
            return;
        };
        if (adjacent.len() >= 4 && rand::random::<u32>() % 3 != 0)
            || !light_at_least(w, *p, 11 - age(id)).await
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
            && neighbors(w, *p).await.is_some_and(|v| v.len() < 2)
        {
            advance(w, *p, id, 3).await;
        }
    }
}

#[async_trait::async_trait]
impl PumpkinBlock for IceBlock {
    fn has_random_tick(&self) -> bool {
        true
    }
    async fn random_tick(&self, _: &Block, w: &Arc<World>, p: &BlockPos) {
        let Some(id) = loaded_state(w, *p).await else {
            return;
        };
        if get_block_by_state_id(id).is_none_or(|b| b.id != Block::ICE.id) {
            return;
        }
        // Vanilla IceBlock melts only from block light (> 11 - opacity = 11), never daylight.
        if block_light_at_least(w, *p, 11).await {
            w.replace_block_state(p, id, Block::WATER.default_state_id, BlockFlags::NOTIFY_ALL)
                .await;
        }
    }
}

#[async_trait::async_trait]
impl PumpkinBlock for SnowLayerBlock {
    fn has_random_tick(&self) -> bool {
        true
    }
    async fn random_tick(&self, _: &Block, w: &Arc<World>, p: &BlockPos) {
        let Some(id) = loaded_state(w, *p).await else {
            return;
        };
        if get_block_by_state_id(id).is_none_or(|b| b.id != Block::SNOW.id) {
            return;
        }
        // Vanilla SnowLayerBlock melts only from block light (> 11, i.e. >= 12), never daylight.
        if block_light_at_least(w, *p, 12).await {
            w.replace_block_state(p, id, Block::AIR.default_state_id, BlockFlags::NOTIFY_ALL)
                .await;
        }
    }
}
