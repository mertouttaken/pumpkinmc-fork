use std::{collections::HashMap, io::Write};

use crate::{
    ClientPacket, VarInt,
    codec::bit_set::BitSet,
    ser::{NetworkWriteExt, WritingError},
};

use pumpkin_data::packet::clientbound::PLAY_LEVEL_CHUNK_WITH_LIGHT;
use pumpkin_macros::packet;
use pumpkin_util::math::ceil_log2;
use pumpkin_world::{
    DIRECT_PALETTE_BITS,
    block::registry::get_light_props_by_state_id,
    chunk::{CHUNK_VOLUME, ChunkData, SUBCHUNK_VOLUME, SUBCHUNKS_COUNT, SubchunkRef},
};

use super::world_admin::{CLightUpdate, ChunkBlockEntity};

const DEFAULT_BIOME_ID: i32 = 10;
const WORLD_HEIGHT: usize = SUBCHUNKS_COUNT * 16;

#[inline]
fn propagate_3d_bfs(light: &mut [u8], opacity: &[u8], buckets: &mut [Vec<u32>; 16], max_y: usize) {
    let max_y_m1 = max_y.saturating_sub(1);
    for lvl in (2..=15usize).rev() {
        let mut cursor = 0;
        while cursor < buckets[lvl].len() {
            let idx = buckets[lvl][cursor] as usize;
            cursor += 1;
            if usize::from(light[idx]) != lvl {
                continue;
            }
            let x = idx & 15;
            let z = (idx >> 4) & 15;
            let y = idx >> 8;
            let cur_lvl = lvl as u8;

            let mut try_neighbor = |n_idx: usize| {
                let op = opacity[n_idx];
                if op >= 15 {
                    return;
                }
                let cost = op.max(1);
                if cur_lvl <= cost {
                    return;
                }
                let next = cur_lvl - cost;
                if next > light[n_idx] {
                    light[n_idx] = next;
                    if next > 1 {
                        buckets[usize::from(next)].push(n_idx as u32);
                    }
                }
            };

            if x > 0 {
                try_neighbor(idx - 1);
            }
            if x < 15 {
                try_neighbor(idx + 1);
            }
            if z > 0 {
                try_neighbor(idx - 16);
            }
            if z < 15 {
                try_neighbor(idx + 16);
            }
            if y > 0 {
                try_neighbor(idx - 256);
            }
            if y < max_y_m1 {
                try_neighbor(idx + 256);
            }
        }
    }
}

#[inline]
fn pack_light_section(slice: &[u8]) -> ([u8; 2048], bool) {
    let mut packed = [0u8; 2048];
    let mut any = false;
    for i in 0..2048 {
        let b = slice[i * 2] | (slice[i * 2 + 1] << 4);
        packed[i] = b;
        any |= b != 0;
    }
    (packed, any)
}

#[derive(Clone, Copy, Default)]
pub struct ChunkLightNeighbors<'a> {
    pub west: Option<&'a ChunkData>,
    pub east: Option<&'a ChunkData>,
    pub north: Option<&'a ChunkData>,
    pub south: Option<&'a ChunkData>,
}

#[inline]
fn highest_non_air_section(chunk: &ChunkData) -> Option<usize> {
    for sec in (0..SUBCHUNKS_COUNT).rev() {
        if !matches!(chunk.blocks.subchunk(sec), SubchunkRef::Homogeneous(0)) {
            return Some(sec);
        }
    }
    None
}

fn fill_chunk_opacity_and_emitters(
    chunk: &ChunkData,
    top_sec: usize,
    opacity: &mut [u8],
    block_light: &mut [u8],
    block_buckets: &mut [Vec<u32>; 16],
) -> bool {
    let mut has_any_emitter = false;
    for sec in 0..=top_sec {
        let base = sec * SUBCHUNK_VOLUME;
        match chunk.blocks.subchunk(sec) {
            SubchunkRef::Homogeneous(0) => {}
            SubchunkRef::Homogeneous(state) => {
                let props = get_light_props_by_state_id(state);
                let op = props >> 4;
                let lum = props & 0x0F;
                if op > 0 {
                    opacity[base..base + SUBCHUNK_VOLUME].fill(op);
                }
                if lum > 0 {
                    has_any_emitter = true;
                    block_light[base..base + SUBCHUNK_VOLUME].fill(lum);
                    if lum > 1 {
                        // Only top and bottom horizontal faces can radiate into neighboring sections.
                        let bucket = &mut block_buckets[usize::from(lum)];
                        for col in 0..256 {
                            bucket.push((base + col) as u32);
                            bucket.push((base + 15 * 256 + col) as u32);
                        }
                    }
                }
            }
            SubchunkRef::Heterogeneous(subchunk) => {
                for (i, &state) in subchunk.iter().enumerate() {
                    if state == 0 {
                        continue;
                    }
                    let props = get_light_props_by_state_id(state);
                    let op = props >> 4;
                    let lum = props & 0x0F;
                    let idx = base + i;
                    if op > 0 {
                        opacity[idx] = op;
                    }
                    if lum > 0 {
                        has_any_emitter = true;
                        block_light[idx] = lum;
                        if lum > 1 {
                            block_buckets[usize::from(lum)].push(idx as u32);
                        }
                    }
                }
            }
        }
    }
    has_any_emitter
}

fn compute_neighbor_block_light(chunk: &ChunkData, top_sec: usize) -> Option<Vec<u8>> {
    // Quick scan to avoid allocating full arrays for emitter-free neighbor chunks.
    let mut has_emitter = false;
    'scan: for sec in 0..=top_sec {
        match chunk.blocks.subchunk(sec) {
            SubchunkRef::Homogeneous(0) => {}
            SubchunkRef::Homogeneous(state) => {
                if (get_light_props_by_state_id(state) & 0x0F) > 1 {
                    has_emitter = true;
                    break 'scan;
                }
            }
            SubchunkRef::Heterogeneous(subchunk) => {
                for &state in subchunk.iter() {
                    if state != 0 && (get_light_props_by_state_id(state) & 0x0F) > 1 {
                        has_emitter = true;
                        break 'scan;
                    }
                }
            }
        }
    }
    if !has_emitter {
        return None;
    }
    let mut opacity = vec![0u8; CHUNK_VOLUME];
    let mut block_light = vec![0u8; CHUNK_VOLUME];
    let mut buckets: [Vec<u32>; 16] = std::array::from_fn(|_| Vec::new());
    fill_chunk_opacity_and_emitters(chunk, top_sec, &mut opacity, &mut block_light, &mut buckets);
    propagate_3d_bfs(&mut block_light, &opacity, &mut buckets, WORLD_HEIGHT);
    Some(block_light)
}

fn compute_chunk_sky_light_base(opacity: &[u8], top_y: usize) -> Vec<u8> {
    let mut sky_light = vec![0u8; top_y * 256];
    for col in 0..256 {
        let mut sky = 15u8;
        for y in (0..top_y).rev() {
            let idx = (y << 8) | col;
            let op = opacity[idx];
            if op == 0 {
                if sky < 15 {
                    sky = sky.saturating_sub(1);
                }
            } else if op >= 15 {
                sky = 0;
            } else {
                sky = sky.saturating_sub(op);
            }
            sky_light[idx] = sky;
        }
    }
    sky_light
}

fn enqueue_internal_sky_edges(
    sky_light: &[u8],
    opacity: &[u8],
    top_y: usize,
    sky_buckets: &mut [Vec<u32>; 16],
) -> bool {
    let mut has_sky_edge = false;
    let top_y_m1 = top_y.saturating_sub(1);
    for y in 0..top_y {
        let y_off = y << 8;
        for z in 0..16 {
            let row_off = y_off | (z << 4);
            for x in 0..16 {
                let idx = row_off | x;
                let lvl = sky_light[idx];
                if lvl < 2 {
                    continue;
                }
                let needs_spread = (x > 0 && opacity[idx - 1] < 15 && sky_light[idx - 1] + 1 < lvl)
                    || (x < 15 && opacity[idx + 1] < 15 && sky_light[idx + 1] + 1 < lvl)
                    || (z > 0 && opacity[idx - 16] < 15 && sky_light[idx - 16] + 1 < lvl)
                    || (z < 15 && opacity[idx + 16] < 15 && sky_light[idx + 16] + 1 < lvl)
                    || (y > 0 && opacity[idx - 256] < 15 && sky_light[idx - 256] + 1 < lvl)
                    || (y < top_y_m1 && opacity[idx + 256] < 15 && sky_light[idx + 256] + 1 < lvl);
                if needs_spread {
                    has_sky_edge = true;
                    sky_buckets[usize::from(lvl)].push(idx as u32);
                }
            }
        }
    }
    has_sky_edge
}

fn compute_neighbor_sky_light(chunk: &ChunkData, top_sec: usize) -> Vec<u8> {
    let top_y = (top_sec + 1) * 16;
    let mut opacity = vec![0u8; top_y * 256];
    for sec in 0..=top_sec {
        let base = sec * SUBCHUNK_VOLUME;
        match chunk.blocks.subchunk(sec) {
            SubchunkRef::Homogeneous(0) => {}
            SubchunkRef::Homogeneous(state) => {
                let op = get_light_props_by_state_id(state) >> 4;
                if op > 0 {
                    opacity[base..base + SUBCHUNK_VOLUME].fill(op);
                }
            }
            SubchunkRef::Heterogeneous(subchunk) => {
                for (i, &state) in subchunk.iter().enumerate() {
                    if state != 0 {
                        let op = get_light_props_by_state_id(state) >> 4;
                        if op > 0 {
                            opacity[base + i] = op;
                        }
                    }
                }
            }
        }
    }
    let mut sky_light = compute_chunk_sky_light_base(&opacity, top_y);
    let mut buckets: [Vec<u32>; 16] = std::array::from_fn(|_| Vec::new());
    if enqueue_internal_sky_edges(&sky_light, &opacity, top_y, &mut buckets) {
        propagate_3d_bfs(&mut sky_light, &opacity, &mut buckets, top_y);
    }
    sky_light
}

#[inline]
fn seed_border_cell(
    light: &mut [u8],
    opacity: &[u8],
    buckets: &mut [Vec<u32>; 16],
    dst_idx: usize,
    edge_lvl: u8,
) -> bool {
    if edge_lvl <= 1 {
        return false;
    }
    let op = opacity[dst_idx];
    if op >= 15 {
        return false;
    }
    let cost = op.max(1);
    if edge_lvl <= cost {
        return false;
    }
    let next = edge_lvl - cost;
    if next > light[dst_idx] {
        light[dst_idx] = next;
        if next > 1 {
            buckets[usize::from(next)].push(dst_idx as u32);
        }
        return true;
    }
    false
}

fn seed_cardinal_border(
    light: &mut [u8],
    opacity: &[u8],
    buckets: &mut [Vec<u32>; 16],
    side: usize,
    max_y: usize,
    mut sample_edge: impl FnMut(usize, usize) -> u8,
) -> bool {
    let mut seeded = false;
    for y in 0..max_y {
        let y_off = y << 8;
        match side {
            // West neighbor (x=15) -> center (x=0)
            0 => {
                for z in 0..16 {
                    let edge = sample_edge(y, (z << 4) | 15);
                    if seed_border_cell(light, opacity, buckets, y_off | (z << 4), edge) {
                        seeded = true;
                    }
                }
            }
            // East neighbor (x=0) -> center (x=15)
            1 => {
                for z in 0..16 {
                    let edge = sample_edge(y, z << 4);
                    if seed_border_cell(light, opacity, buckets, y_off | (z << 4) | 15, edge) {
                        seeded = true;
                    }
                }
            }
            // North neighbor (z=15) -> center (z=0)
            2 => {
                for x in 0..16 {
                    let edge = sample_edge(y, (15 << 4) | x);
                    if seed_border_cell(light, opacity, buckets, y_off | x, edge) {
                        seeded = true;
                    }
                }
            }
            // South neighbor (z=0) -> center (z=15)
            _ => {
                for x in 0..16 {
                    let edge = sample_edge(y, x);
                    if seed_border_cell(light, opacity, buckets, y_off | (15 << 4) | x, edge) {
                        seeded = true;
                    }
                }
            }
        }
    }
    seeded
}

pub fn build_chunk_light(
    chunk: &ChunkData,
) -> (
    BitSet,
    BitSet,
    BitSet,
    BitSet,
    Vec<[u8; 2048]>,
    Vec<[u8; 2048]>,
) {
    build_chunk_light_with_neighbors(chunk, ChunkLightNeighbors::default())
}

pub fn build_chunk_light_with_neighbors(
    chunk: &ChunkData,
    neighbors: ChunkLightNeighbors<'_>,
) -> (
    BitSet,
    BitSet,
    BitSet,
    BitSet,
    Vec<[u8; 2048]>,
    Vec<[u8; 2048]>,
) {
    let highest_non_air_sec = highest_non_air_section(chunk);
    let neighbor_list = [
        neighbors.west,
        neighbors.east,
        neighbors.north,
        neighbors.south,
    ];
    let neighbor_tops: [Option<usize>; 4] =
        std::array::from_fn(|i| neighbor_list[i].and_then(highest_non_air_section));
    let neighbor_block_lights: [Option<Vec<u8>>; 4] = std::array::from_fn(|i| {
        let n = neighbor_list[i]?;
        let top = neighbor_tops[i]?;
        compute_neighbor_block_light(n, top)
    });
    let has_neighbor_block_light = neighbor_block_lights.iter().any(Option::is_some);

    // Fast-path for completely empty (homogeneous air) chunks with no neighbor block light bleed.
    if highest_non_air_sec.is_none() && !has_neighbor_block_light {
        // Every section 0..24 plus above-world section (bit 25) has full sky light; below-world (bit 0) is empty.
        let mut sky_mask: i64 = 0;
        let mut sky_sections = Vec::with_capacity(SUBCHUNKS_COUNT + 1);
        for sec in 0..=SUBCHUNKS_COUNT {
            sky_mask |= 1i64 << (sec + 1);
            sky_sections.push([0xFFu8; 2048]);
        }
        let empty_sky_mask: i64 = 1i64;
        let empty_block_mask: i64 = (1i64 << (SUBCHUNKS_COUNT + 2)) - 1;
        return (
            BitSet(Box::new([sky_mask])),
            BitSet(Box::new([0])),
            BitSet(Box::new([empty_sky_mask])),
            BitSet(Box::new([empty_block_mask])),
            sky_sections,
            Vec::new(),
        );
    }

    let mut opacity = vec![0u8; CHUNK_VOLUME];
    let mut block_light = vec![0u8; CHUNK_VOLUME];
    let mut block_buckets: [Vec<u32>; 16] = std::array::from_fn(|_| Vec::new());
    let mut has_any_emitter = if let Some(top_sec) = highest_non_air_sec {
        fill_chunk_opacity_and_emitters(
            chunk,
            top_sec,
            &mut opacity,
            &mut block_light,
            &mut block_buckets,
        )
    } else {
        false
    };

    for (side, n_light) in neighbor_block_lights.iter().enumerate() {
        if let Some(n_light) = n_light {
            if seed_cardinal_border(
                &mut block_light,
                &opacity,
                &mut block_buckets,
                side,
                WORLD_HEIGHT,
                |y, col| n_light[(y << 8) | col],
            ) {
                has_any_emitter = true;
            }
        }
    }

    if has_any_emitter {
        propagate_3d_bfs(&mut block_light, &opacity, &mut block_buckets, WORLD_HEIGHT);
    }

    let sky_light = highest_non_air_sec.map(|top_sec| {
        let top_y = (top_sec + 1) * 16;
        let mut sky_light = compute_chunk_sky_light_base(&opacity, top_y);
        let mut sky_buckets: [Vec<u32>; 16] = std::array::from_fn(|_| Vec::new());
        let mut has_sky_edge =
            enqueue_internal_sky_edges(&sky_light, &opacity, top_y, &mut sky_buckets);

        for side in 0..4 {
            let Some(n) = neighbor_list[side] else {
                continue;
            };
            let seeded = if let Some(n_top_sec) = neighbor_tops[side] {
                let n_top_y = (n_top_sec + 1) * 16;
                let n_sky = compute_neighbor_sky_light(n, n_top_sec);
                seed_cardinal_border(
                    &mut sky_light,
                    &opacity,
                    &mut sky_buckets,
                    side,
                    top_y,
                    |y, col| {
                        if y < n_top_y {
                            n_sky[(y << 8) | col]
                        } else {
                            15
                        }
                    },
                )
            } else {
                // Empty neighbor chunk has full sky light (15) on every border cell.
                seed_cardinal_border(
                    &mut sky_light,
                    &opacity,
                    &mut sky_buckets,
                    side,
                    top_y,
                    |_, _| 15,
                )
            };
            if seeded {
                has_sky_edge = true;
            }
        }

        if has_sky_edge {
            propagate_3d_bfs(&mut sky_light, &opacity, &mut sky_buckets, top_y);
        }
        (top_sec, sky_light)
    });

    let mut sky_sections = Vec::with_capacity(SUBCHUNKS_COUNT + 1);
    let mut block_sections = Vec::with_capacity(SUBCHUNKS_COUNT);
    // Bit 0 = section below world (-1), bits 1..=24 = world sections 0..24, bit 25 = section above world.
    let mut sky_mask: i64 = 0;
    let mut empty_sky_mask: i64 = 1i64;
    let mut block_mask: i64 = 0;
    let mut empty_block_mask: i64 = 1i64;

    for section_idx in 0..SUBCHUNKS_COUNT {
        let bit = 1i64 << (section_idx + 1);
        if let Some((top_sec, ref sky_arr)) = sky_light
            && section_idx <= top_sec
        {
            let base = section_idx * SUBCHUNK_VOLUME;
            let (sky, has_sky) = pack_light_section(&sky_arr[base..base + SUBCHUNK_VOLUME]);
            if has_sky {
                sky_mask |= bit;
                sky_sections.push(sky);
            } else {
                empty_sky_mask |= bit;
            }
        } else {
            sky_mask |= bit;
            sky_sections.push([0xFFu8; 2048]);
        }

        if has_any_emitter {
            let base = section_idx * SUBCHUNK_VOLUME;
            let (block, has_block) = pack_light_section(&block_light[base..base + SUBCHUNK_VOLUME]);
            if has_block {
                block_mask |= bit;
                block_sections.push(block);
            } else {
                empty_block_mask |= bit;
            }
        } else {
            empty_block_mask |= bit;
        }
    }

    // Above-world light section (bit 25): full sky light, empty block light.
    let top_bit = 1i64 << (SUBCHUNKS_COUNT + 1);
    sky_mask |= top_bit;
    sky_sections.push([0xFFu8; 2048]);
    empty_block_mask |= top_bit;

    (
        BitSet(Box::new([sky_mask])),
        BitSet(Box::new([block_mask])),
        BitSet(Box::new([empty_sky_mask])),
        BitSet(Box::new([empty_block_mask])),
        sky_sections,
        block_sections,
    )
}

pub fn chunk_light_packet(chunk: &ChunkData) -> CLightUpdate {
    chunk_light_packet_with_neighbors(chunk, ChunkLightNeighbors::default())
}

pub fn chunk_light_packet_with_neighbors(
    chunk: &ChunkData,
    neighbors: ChunkLightNeighbors<'_>,
) -> CLightUpdate {
    let (
        sky_light_mask,
        block_light_mask,
        empty_sky_light_mask,
        empty_block_light_mask,
        sky_updates,
        block_updates,
    ) = build_chunk_light_with_neighbors(chunk, neighbors);
    CLightUpdate {
        chunk_x: chunk.position.x.into(),
        chunk_z: chunk.position.z.into(),
        sky_light_mask,
        block_light_mask,
        empty_sky_light_mask,
        empty_block_light_mask,
        sky_updates,
        block_updates,
    }
}

#[packet(PLAY_LEVEL_CHUNK_WITH_LIGHT)]
pub struct CChunkData<'a> {
    pub chunk: &'a ChunkData,
    pub biomes: Option<&'a [i32]>,
    pub block_entities: &'a [ChunkBlockEntity],
    pub neighbors: ChunkLightNeighbors<'a>,
}

impl<'a> CChunkData<'a> {
    pub fn new(chunk: &'a ChunkData) -> Self {
        Self {
            chunk,
            biomes: None,
            block_entities: &[],
            neighbors: ChunkLightNeighbors::default(),
        }
    }

    pub fn with_extras(
        chunk: &'a ChunkData,
        biomes: Option<&'a [i32]>,
        block_entities: &'a [ChunkBlockEntity],
    ) -> Self {
        Self {
            chunk,
            biomes,
            block_entities,
            neighbors: ChunkLightNeighbors::default(),
        }
    }

    pub fn with_extras_and_neighbors(
        chunk: &'a ChunkData,
        biomes: Option<&'a [i32]>,
        block_entities: &'a [ChunkBlockEntity],
        neighbors: ChunkLightNeighbors<'a>,
    ) -> Self {
        Self {
            chunk,
            biomes,
            block_entities,
            neighbors,
        }
    }
}

fn write_single_palette(data_buf: &mut Vec<u8>, state: u16) -> Result<(), WritingError> {
    data_buf.write_u8_be(0)?;
    data_buf.write_var_int(&VarInt(i32::from(state)))?;
    data_buf.write_var_int(&VarInt(0))
}

fn write_heterogeneous_subchunk(
    data_buf: &mut Vec<u8>,
    subchunk: &[u16; SUBCHUNK_VOLUME],
) -> Result<(), WritingError> {
    let mut block_count: i16 = 0;
    let mut palette: Vec<u16> = Vec::with_capacity(16);
    let mut palette_map: Option<HashMap<u16, u8>> = None;
    let mut indices = [0u8; SUBCHUNK_VOLUME];
    let mut direct = false;

    let first = subchunk[0];
    palette.push(first);
    let mut last_state = first;
    let mut last_idx: u8 = 0;

    for (pos, &state) in subchunk.iter().enumerate() {
        if state != 0 {
            block_count += 1;
        }
        if direct {
            continue;
        }
        if state == last_state {
            indices[pos] = last_idx;
            continue;
        }
        let idx = if let Some(map) = palette_map.as_mut() {
            if let Some(&existing) = map.get(&state) {
                existing
            } else if palette.len() < 256 {
                let next = palette.len() as u8;
                palette.push(state);
                map.insert(state, next);
                next
            } else {
                direct = true;
                continue;
            }
        } else if let Some(existing) = palette.iter().position(|&b| b == state) {
            existing as u8
        } else {
            let next = palette.len() as u8;
            palette.push(state);
            if palette.len() > 16 {
                let mut map = HashMap::with_capacity(32);
                for (i, &id) in palette.iter().enumerate() {
                    map.insert(id, i as u8);
                }
                palette_map = Some(map);
            }
            next
        };
        last_state = state;
        last_idx = idx;
        indices[pos] = idx;
    }

    data_buf.write_i16_be(block_count)?;

    if direct {
        data_buf.write_u8_be(DIRECT_PALETTE_BITS as u8)?;
        let per_long = 64 / DIRECT_PALETTE_BITS as usize;
        let data_array_len = SUBCHUNK_VOLUME.div_ceil(per_long);
        data_buf.write_var_int(&VarInt(data_array_len as i32))?;
        data_buf.reserve(data_array_len * 8);
        for block_clump in subchunk.chunks(per_long) {
            let mut out_long: u64 = 0;
            for (i, &block) in block_clump.iter().enumerate() {
                out_long |= u64::from(block) << (i as u32 * DIRECT_PALETTE_BITS);
            }
            data_buf.write_i64_be(out_long as i64)?;
        }
    } else if palette.len() == 1 {
        write_single_palette(data_buf, palette[0])?;
    } else {
        let bits = u32::from(ceil_log2(palette.len() as u32)).max(4);
        data_buf.write_u8_be(bits as u8)?;
        data_buf.write_var_int(&VarInt(palette.len() as i32))?;
        for &id in &palette {
            data_buf.write_var_int(&VarInt(i32::from(id)))?;
        }

        let per_long = 64 / bits as usize;
        let data_array_len = SUBCHUNK_VOLUME.div_ceil(per_long);
        data_buf.write_var_int(&VarInt(data_array_len as i32))?;
        data_buf.reserve(data_array_len * 8);
        for clump in indices.chunks(per_long) {
            let mut out_long: u64 = 0;
            for (i, &idx) in clump.iter().enumerate() {
                out_long |= u64::from(idx) << (i as u32 * bits);
            }
            data_buf.write_i64_be(out_long as i64)?;
        }
    }

    Ok(())
}

impl ClientPacket for CChunkData<'_> {
    fn write_packet_data(&self, write: impl Write) -> Result<(), WritingError> {
        let mut write = write;

        // Chunk X
        write.write_i32_be(self.chunk.position.x)?;
        // Chunk Z
        write.write_i32_be(self.chunk.position.z)?;

        pumpkin_nbt::serializer::to_bytes_unnamed(&self.chunk.heightmap, &mut write)
            .map_err(|err| WritingError::Serde(err.to_string()))?;

        let mut data_buf = Vec::with_capacity(4096);

        for section_idx in 0..SUBCHUNKS_COUNT {
            match self.chunk.blocks.subchunk(section_idx) {
                SubchunkRef::Homogeneous(state) => {
                    let block_count = if state == 0 {
                        0i16
                    } else {
                        SUBCHUNK_VOLUME as i16
                    };
                    data_buf.write_i16_be(block_count)?;
                    write_single_palette(&mut data_buf, state)?;
                }
                SubchunkRef::Heterogeneous(subchunk) => {
                    write_heterogeneous_subchunk(&mut data_buf, subchunk)?;
                }
            }

            // Biomes (single-valued palette per subchunk)
            let biome_id = self
                .biomes
                .and_then(|list| list.get(section_idx).copied())
                .unwrap_or(DEFAULT_BIOME_ID);
            data_buf.write_u8_be(0)?;
            data_buf.write_var_int(&VarInt(biome_id))?;
            data_buf.write_var_int(&VarInt(0))?;
        }

        // Size & Data
        write.write_var_int(&VarInt(data_buf.len() as i32))?;
        write.write_slice(&data_buf)?;

        // Block entities
        write.write_list(self.block_entities, |w, be| {
            let packed_xz = ((be.local_x & 0x0f) << 4) | (be.local_z & 0x0f);
            w.write_u8_be(packed_xz)?;
            w.write_i16_be(be.y)?;
            w.write_var_int(&be.kind)?;
            let bytes = pumpkin_nbt::Nbt::new(String::new(), be.data.clone()).write_unnamed();
            w.write_slice(&bytes)
        })?;

        let (
            sky_light_mask,
            block_light_mask,
            empty_sky_light_mask,
            empty_block_light_mask,
            sky_sections,
            block_sections,
        ) = build_chunk_light_with_neighbors(self.chunk, self.neighbors);

        write.write_bitset(&sky_light_mask)?;
        write.write_bitset(&block_light_mask)?;
        write.write_bitset(&empty_sky_light_mask)?;
        write.write_bitset(&empty_block_light_mask)?;

        write.write_var_int(&sky_sections.len().into())?;
        for section in &sky_sections {
            write.write_var_int(&VarInt(section.len() as i32))?;
            write.write_slice(section)?;
        }

        write.write_var_int(&block_sections.len().into())?;
        for section in &block_sections {
            write.write_var_int(&VarInt(section.len() as i32))?;
            write.write_slice(section)?;
        }

        Ok(())
    }
}
