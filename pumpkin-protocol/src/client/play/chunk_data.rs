use std::io::Write;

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
    chunk::{ChunkData, SUBCHUNKS_COUNT},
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
    let subchunks: Vec<_> = chunk.blocks.array_iter_subchunks().collect();
    let mut sky_reversed = Vec::with_capacity(subchunks.len());
    let mut block_reversed = Vec::with_capacity(subchunks.len());

    for subchunk in subchunks.iter().rev() {
        let mut sky = [0u8; 2048];
        let mut block = [0u8; 2048];
        let mut has_block_light = false;
        for y in (0..16).rev() {
            for z in 0..16 {
                for x in 0..16 {
                    let idx = (y * 16 + z) * 16 + x;
                    let state = subchunk[idx];
                    let col = z * 16 + x;
                    if state != 0 {
                        exposed[col] = false;
                    }
                    let sky_level = if exposed[col] { 15u8 } else { 0u8 };
                    let nibble_idx = idx / 2;
                    if idx % 2 == 1 {
                        sky[nibble_idx] |= sky_level << 4;
                    } else {
                        sky[nibble_idx] |= sky_level;
                    }
                    if state != 0
                        && let Some(st) =
                            pumpkin_world::block::registry::get_state_by_state_id(state)
                        && st.luminance > 0
                    {
                        let lum = st.luminance.min(15);
                        if idx % 2 == 1 {
                            block[nibble_idx] |= lum << 4;
                        } else {
                            block[nibble_idx] |= lum;
                        }
                        has_block_light = true;
                    }
                }
            }
        }
        sky_reversed.push(sky);
        block_reversed.push((block, has_block_light));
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

impl ClientPacket for CChunkData<'_> {
    fn write_packet_data(&self, write: impl Write) -> Result<(), WritingError> {
        let mut write = write;

        // Chunk X
        write.write_i32_be(self.chunk.position.x)?;
        // Chunk Z
        write.write_i32_be(self.chunk.position.z)?;

        pumpkin_nbt::serializer::to_bytes_unnamed(&self.chunk.heightmap, &mut write)
            .map_err(|err| WritingError::Serde(err.to_string()))?;

        let mut data_buf = Vec::new();

        for (section_idx, subchunk) in self.chunk.blocks.array_iter_subchunks().enumerate() {
            let block_count = subchunk.iter().filter(|&&id| id != 0).count() as i16;
            // Block count
            data_buf.write_i16_be(block_count)?;

            // Block states
            let palette = &subchunk;
            enum PaletteType {
                Single,
                Indirect(u32),
                Direct,
            }
            let palette_type = {
                let palette_bit_len = ceil_log2(palette.len() as u32);
                if palette_bit_len == 0 {
                    PaletteType::Single
                } else if palette_bit_len <= 4 {
                    PaletteType::Indirect(4)
                } else if palette_bit_len <= 8 {
                    PaletteType::Indirect(palette_bit_len as u32)
                } else {
                    PaletteType::Direct
                }
            };

            match palette_type {
                PaletteType::Single => {
                    data_buf.write_u8_be(0)?;
                    data_buf.write_var_int(&VarInt(*palette.first().unwrap() as i32))?;
                    data_buf.write_var_int(&VarInt(0))?;
                }
                PaletteType::Indirect(block_size) => {
                    data_buf.write_u8_be(block_size as u8)?;
                    data_buf.write_var_int(&VarInt(palette.len() as i32 - 1))?;

                    for id in palette.iter() {
                        data_buf.write_var_int(&VarInt(*id as i32))?;
                    }

                    let data_array_len = subchunk.len().div_ceil(64 / block_size as usize);
                    data_buf.write_var_int(&VarInt(data_array_len as i32))?;

                    data_buf.reserve(data_array_len * 8);
                    for block_clump in subchunk.chunks(64 / block_size as usize) {
                        let mut out_long: i64 = 0;
                        for block in block_clump.iter().rev() {
                            let index = palette
                                .iter()
                                .position(|b| b == block)
                                .expect("Block state present in subchunk palette");
                            out_long = (out_long << block_size) | (index as i64);
                        }
                        data_buf.write_i64_be(out_long)?;
                    }
                }
                PaletteType::Direct => {
                    data_buf.write_u8_be(DIRECT_PALETTE_BITS as u8)?;
                    let data_array_len = subchunk.len().div_ceil(64 / DIRECT_PALETTE_BITS as usize);
                    data_buf.write_var_int(&VarInt(data_array_len as i32))?;

                    data_buf.reserve(data_array_len * 8);
                    for block_clump in subchunk.chunks(64 / DIRECT_PALETTE_BITS as usize) {
                        let mut out_long: i64 = 0;
                        for (i, &block) in block_clump.iter().enumerate() {
                            out_long |= (block as i64) << (i as u32 * DIRECT_PALETTE_BITS);
                        }
                        data_buf.write_i64_be(out_long)?;
                    }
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
