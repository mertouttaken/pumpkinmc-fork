use std::{cell::Cell, io::Write};

use crate::{
    ClientPacket, VarInt,
    ser::{NetworkWriteExt, WritingError},
};

use pumpkin_data::packet::clientbound::PLAY_LEVEL_CHUNK_WITH_LIGHT;
use pumpkin_macros::packet;
use pumpkin_util::math::ceil_log2;
use pumpkin_world::{
    DIRECT_PALETTE_BITS,
    chunk::{ChunkData, SUBCHUNK_VOLUME, SUBCHUNKS_COUNT, SubchunkRef},
};

use super::world_admin::{CLightUpdate, ChunkBlockEntity};

const DEFAULT_BIOME_ID: i32 = 10;
#[path = "chunk_light.rs"]
mod lighting;
pub use lighting::{ChunkLightNeighbors, build_chunk_light, build_chunk_light_with_neighbors};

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

impl CLightUpdate {
    /// Keep sections 4..20 and their boundary lights, in mask order.
    pub fn for_dimension(mut self, compact: bool) -> Self {
        if !compact {
            return self;
        }
        let mask = self.block_light_mask.0[0];
        let all = (1i64 << 18) - 1;
        let before = (mask & 15).count_ones() as usize;
        let selected = (mask >> 4) & all;
        self.block_updates
            .truncate(before + selected.count_ones() as usize);
        self.block_updates.drain(..before);
        self.block_light_mask.0[0] = selected;
        self.empty_block_light_mask.0[0] = all ^ selected;
        self.sky_updates.clear();
        self.sky_light_mask.0[0] = 0;
        self.empty_sky_light_mask.0[0] = all;
        self
    }
}
#[packet(PLAY_LEVEL_CHUNK_WITH_LIGHT)]
pub struct CChunkData<'a> {
    pub chunk: &'a ChunkData,
    pub compact_dimension: bool,
    pub biome_bits: u8,
    pub biomes: Option<&'a [i32]>,
    pub block_entities: &'a [ChunkBlockEntity],
    pub neighbors: ChunkLightNeighbors<'a>,
}

impl<'a> CChunkData<'a> {
    pub fn new(chunk: &'a ChunkData) -> Self {
        Self {
            compact_dimension: false,
            biome_bits: 7,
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
            compact_dimension: false,
            biome_bits: 7,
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
            compact_dimension: false,
            biome_bits: 7,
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
    // Reuse one byte per possible state on each encoding thread. Hints are
    // validated against the current palette, so old sections need no clearing.
    thread_local! {
        static HINTS: [Cell<u8>; 1 << 16] = const { [const { Cell::new(0) }; 1 << 16] };
    }
    let mut entries = [0u16; 256];
    let mut indices = [0u8; SUBCHUNK_VOLUME];
    let mut len = 0usize;
    let mut direct = false;
    HINTS.with(|hints| {
        for (pos, &state) in subchunk.iter().enumerate() {
            block_count += i16::from(state != 0);
            let hint = &hints[usize::from(state)];
            let idx = usize::from(hint.get());
            if idx < len && entries[idx] == state {
                indices[pos] = idx as u8;
            } else if len < entries.len() {
                entries[len] = state;
                hint.set(len as u8);
                indices[pos] = len as u8;
                len += 1;
            } else {
                // Direct encoding still needs the count for the entire section.
                block_count += subchunk[pos + 1..].iter().filter(|&&id| id != 0).count() as i16;
                direct = true;
                break;
            }
        }
    });
    let palette = &entries[..len];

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
        for &id in palette {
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

        let sections = if self.compact_dimension {
            4..20
        } else {
            0..SUBCHUNKS_COUNT
        };
        let heightmap = self.chunk.wire_heightmaps(sections.clone());
        pumpkin_nbt::serializer::to_bytes_unnamed(&heightmap, &mut write)
            .map_err(|err| WritingError::Serde(err.to_string()))?;

        let mut data_buf = Vec::with_capacity(4096);

        for section_idx in sections {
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

            if let Some(ids) = self.biomes.filter(|b| b.len() == 64 * SUBCHUNKS_COUNT) {
                let cells = &ids[section_idx * 64..section_idx * 64 + 64];
                let mut palette = Vec::with_capacity(8);
                let mut indices = [0usize; 64];
                for (n, &id) in cells.iter().enumerate() {
                    indices[n] = palette.iter().position(|&v| v == id).unwrap_or_else(|| {
                        palette.push(id);
                        palette.len() - 1
                    });
                }
                let direct = palette.len() > 8;
                let bits = if direct {
                    self.biome_bits.clamp(4, 32)
                } else {
                    palette.len().next_power_of_two().trailing_zeros() as u8
                };
                data_buf.write_u8_be(bits)?;
                if !direct {
                    if bits != 0 {
                        data_buf.write_var_int(&VarInt(palette.len() as i32))?;
                    }
                    for id in palette {
                        data_buf.write_var_int(&VarInt(id))?;
                    }
                }
                if bits == 0 {
                    data_buf.write_var_int(&VarInt(0))?;
                } else {
                    // Protocol 769 pads each word, never split an index across longs.
                    let per = 64 / usize::from(bits);
                    data_buf.write_var_int(&VarInt(64usize.div_ceil(per) as i32))?;
                    for base in (0..64).step_by(per) {
                        let mut word = 0u64;
                        for n in base..64.min(base + per) {
                            let v = if direct {
                                cells[n] as u64
                            } else {
                                indices[n] as u64
                            };
                            word |= v << ((n - base) * usize::from(bits));
                        }
                        data_buf.write_i64_be(word as i64)?;
                    }
                }
                continue;
            }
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
        let visible;
        let entities = if self.compact_dimension {
            visible = self
                .block_entities
                .iter()
                .filter(|be| (0..256).contains(&be.y))
                .collect::<Vec<_>>();
            visible
        } else {
            self.block_entities.iter().collect::<Vec<_>>()
        };
        write.write_list(&entities, |w, be| {
            let packed_xz = ((be.local_x & 0x0f) << 4) | (be.local_z & 0x0f);
            w.write_u8_be(packed_xz)?;
            w.write_i16_be(be.y)?;
            w.write_var_int(&be.kind)?;
            let mut nbt_writer = pumpkin_nbt::serializer::WriteAdaptor::new(w);
            nbt_writer
                .write_u8_be(pumpkin_nbt::COMPOUND_ID)
                .map_err(|err| WritingError::Serde(err.to_string()))?;
            be.data
                .serialize_content(&mut nbt_writer)
                .map_err(|err| WritingError::Serde(err.to_string()))
        })?;

        let CLightUpdate {
            sky_light_mask,
            block_light_mask,
            empty_sky_light_mask,
            empty_block_light_mask,
            sky_updates: sky_sections,
            block_updates: block_sections,
            ..
        } = chunk_light_packet_with_neighbors(self.chunk, self.neighbors)
            .for_dimension(self.compact_dimension);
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
