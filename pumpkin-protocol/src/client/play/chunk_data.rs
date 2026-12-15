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
    block::registry::get_luminance_by_state_id,
    chunk::{ChunkData, SUBCHUNK_VOLUME, SUBCHUNKS_COUNT, SubchunkRef},
};

use super::world_admin::{CLightUpdate, ChunkBlockEntity};

const DEFAULT_BIOME_ID: i32 = 10;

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
    let mut sky_sections = Vec::with_capacity(SUBCHUNKS_COUNT);
    let mut block_sections = Vec::with_capacity(SUBCHUNKS_COUNT);
    let mut sky_mask: i64 = 0;
    let mut block_mask: i64 = 0;
    let mut empty_block_mask: i64 = 0;

    // Track sky exposure top-down per (x, z) column.
    let mut exposed = [true; 256];
    let mut exposed_count: u16 = 256;
    let mut sky_reversed = Vec::with_capacity(SUBCHUNKS_COUNT);
    let mut block_reversed = Vec::with_capacity(SUBCHUNKS_COUNT);

    for section_idx in (0..SUBCHUNKS_COUNT).rev() {
        match chunk.blocks.subchunk(section_idx) {
            SubchunkRef::Homogeneous(0) => {
                let sky = if exposed_count == 256 {
                    [0xFFu8; 2048]
                } else if exposed_count == 0 {
                    [0u8; 2048]
                } else {
                    let mut row = [0u8; 128];
                    for pair in 0..128 {
                        let lo = if exposed[pair * 2] { 0x0Fu8 } else { 0u8 };
                        let hi = if exposed[pair * 2 + 1] { 0xF0u8 } else { 0u8 };
                        row[pair] = lo | hi;
                    }
                    let mut sky = [0u8; 2048];
                    for y in 0..16 {
                        sky[y * 128..(y + 1) * 128].copy_from_slice(&row);
                    }
                    sky
                };
                sky_reversed.push(sky);
                block_reversed.push(([0u8; 2048], false));
            }
            SubchunkRef::Homogeneous(state) => {
                if exposed_count > 0 {
                    exposed.fill(false);
                    exposed_count = 0;
                }
                let lum = get_luminance_by_state_id(state);
                let (block, has_block_light) = if lum > 0 {
                    ([(lum << 4) | lum; 2048], true)
                } else {
                    ([0u8; 2048], false)
                };
                sky_reversed.push([0u8; 2048]);
                block_reversed.push((block, has_block_light));
            }
            SubchunkRef::Heterogeneous(subchunk) => {
                let mut sky = [0u8; 2048];
                let mut block = [0u8; 2048];
                let mut has_block_light = false;
                for y in (0..16).rev() {
                    let y_off = y * 256;
                    for z in 0..16 {
                        let row_off = y_off + z * 16;
                        let col_off = z * 16;
                        for x in 0..16 {
                            let idx = row_off + x;
                            let state = subchunk[idx];
                            let col = col_off + x;
                            if state != 0 && exposed[col] {
                                exposed[col] = false;
                                exposed_count -= 1;
                            }
                            if exposed[col] {
                                let nibble_idx = idx >> 1;
                                if idx & 1 == 1 {
                                    sky[nibble_idx] |= 0xF0;
                                } else {
                                    sky[nibble_idx] |= 0x0F;
                                }
                            }
                            if state != 0 {
                                let lum = get_luminance_by_state_id(state);
                                if lum > 0 {
                                    let nibble_idx = idx >> 1;
                                    if idx & 1 == 1 {
                                        block[nibble_idx] |= lum << 4;
                                    } else {
                                        block[nibble_idx] |= lum;
                                    }
                                    has_block_light = true;
                                }
                            }
                        }
                    }
                }
                sky_reversed.push(sky);
                block_reversed.push((block, has_block_light));
            }
        }
    }

    for (section_idx, (sky, (block, has_block_light))) in sky_reversed
        .into_iter()
        .rev()
        .zip(block_reversed.into_iter().rev())
        .enumerate()
    {
        // Light masks include 1 section below world (-1) and 1 above world, so index shifts by +1.
        let bit = 1i64 << (section_idx + 1);
        sky_mask |= bit;
        sky_sections.push(sky);
        if has_block_light {
            block_mask |= bit;
            block_sections.push(block);
        } else {
            empty_block_mask |= bit;
        }
    }

    (
        BitSet(Box::new([sky_mask])),
        BitSet(Box::new([block_mask])),
        BitSet(Box::new([0])),
        BitSet(Box::new([empty_block_mask])),
        sky_sections,
        block_sections,
    )
}

pub fn chunk_light_packet(chunk: &ChunkData) -> CLightUpdate {
    let (
        sky_light_mask,
        block_light_mask,
        empty_sky_light_mask,
        empty_block_light_mask,
        sky_updates,
        block_updates,
    ) = build_chunk_light(chunk);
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
}

impl<'a> CChunkData<'a> {
    pub fn new(chunk: &'a ChunkData) -> Self {
        Self {
            chunk,
            biomes: None,
            block_entities: &[],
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
        ) = build_chunk_light(self.chunk);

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
