use std::collections::HashMap;

use pumpkin_data::{block::Block, chunk::ChunkStatus};
use pumpkin_nbt::{from_bytes, nbt_long_array};

use pumpkin_util::math::{ceil_log2, position::BlockPos, vector2::Vector2};
use serde::{Deserialize, Serialize};

use crate::block::ChunkBlockState;

use super::{
    ChunkBlocks, ChunkData, ChunkHeightmaps, ChunkParsingError, SUBCHUNK_VOLUME, ScheduledTick,
    TickPriority,
};

pub mod anvil;
pub mod linear;

// I can't use an tag because it will break ChunkNBT, but status need to have a big S, so "Status"
#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
pub struct ChunkStatusWrapper {
    status: ChunkStatus,
}

impl ChunkData {
    pub fn from_bytes(
        chunk_data: &[u8],
        position: Vector2<i32>,
    ) -> Result<Self, ChunkParsingError> {
        // TODO: Implement chunk stages?
        if from_bytes::<ChunkStatusWrapper>(chunk_data)
            .map_err(ChunkParsingError::FailedReadStatus)?
            .status
            != ChunkStatus::Full
        {
            return Err(ChunkParsingError::ChunkNotGenerated);
        }

        let chunk_data = from_bytes::<ChunkNbt>(chunk_data)
            .map_err(|e| ChunkParsingError::ErrorDeserializingChunk(e.to_string()))?;

        if chunk_data.x_pos != position.x || chunk_data.z_pos != position.z {
            return Err(ChunkParsingError::ErrorDeserializingChunk(format!(
                "Expected data for chunk {},{} but got it for {},{}!",
                position.x, position.z, chunk_data.x_pos, chunk_data.z_pos,
            )));
        }

        // this needs to be boxed, otherwise it will cause a stack-overflow
        let mut blocks = ChunkBlocks::Homogeneous(0);
        let invalid = |reason: &str| ChunkParsingError::ErrorDeserializingChunk(reason.into());
        let mut seen = [false; super::SUBCHUNKS_COUNT];
        for section in chunk_data.sections {
            let Some(block_states) = section.block_states else {
                continue;
            };
            // Java omits empty sections and may include light-only sections outside the world.
            let y = (i16::from(section.y) + 4) as usize;
            if y >= seen.len() || seen[y] {
                return Err(invalid("Invalid or duplicate section Y"));
            }
            seen[y] = true;
            if block_states.palette.is_empty() || block_states.palette.len() > SUBCHUNK_VOLUME {
                return Err(invalid("Invalid section palette size"));
            }
            let palette = block_states
                .palette
                .iter()
                .map(ChunkBlockState::from_palette)
                .collect::<Vec<_>>();

            if block_states.data.is_none() && palette.len() != 1 {
                return Err(invalid("Missing packed block data"));
            }
            if block_states.data.is_none() || palette.len() == 1 {
                let block_id = palette[0].get_id();
                if block_id != 0 {
                    blocks.set_subchunk(y, crate::chunk::SubchunkBlocks::Homogeneous(block_id));
                }
                continue;
            }
            // How many bits each block has in one of the palette u64s
            let block_bit_size = if palette.len() < 16 {
                4
            } else {
                ceil_log2(palette.len() as u32).max(4)
            };
            // How many blocks there are in one of the palettes u64s
            let blocks_in_palette = 64 / block_bit_size;

            let mask = (1 << block_bit_size) - 1;
            let words = SUBCHUNK_VOLUME.div_ceil(blocks_in_palette as usize);
            let data = block_states
                .data
                .as_ref()
                .ok_or_else(|| invalid("Missing section data"))?;
            if data.len() != words {
                return Err(invalid("Invalid section data length"));
            }
            // Resolve palette IDs once per section (O(palette.len()) instead of O(4096)).
            let mut palette_ids = Vec::with_capacity(palette.len());
            for entry in palette {
                palette_ids.push(entry.get_id());
            }
            let mut sub_blocks = Box::new([0u16; SUBCHUNK_VOLUME]);
            let mut local_idx = 0usize;
            let mut first_id = 0u16;
            let mut all_same = true;
            'block_loop: for &word in data.iter().take(words) {
                for i in 0..blocks_in_palette {
                    let index = ((word >> (i * block_bit_size)) & mask) as usize;
                    let &id = palette_ids
                        .get(index)
                        .ok_or_else(|| invalid("Invalid block palette index"))?;
                    if local_idx == 0 {
                        first_id = id;
                    } else if id != first_id {
                        all_same = false;
                    }
                    sub_blocks[local_idx] = id;
                    local_idx += 1;
                    if local_idx == SUBCHUNK_VOLUME {
                        break 'block_loop;
                    }
                }
            }
            let subchunk = if all_same {
                crate::chunk::SubchunkBlocks::Homogeneous(first_id)
            } else {
                crate::chunk::SubchunkBlocks::Heterogeneous(sub_blocks)
            };
            blocks.set_subchunk(y, subchunk);
        }

        let parse_ticks =
            |ticks: &[SerializedScheduledTick]| -> Result<Vec<ScheduledTick>, ChunkParsingError> {
                let mut out = Vec::with_capacity(ticks.len());
                for tick in ticks {
                    let priority = TickPriority::from_i32_checked(tick.priority)
                        .ok_or_else(|| invalid("Invalid tick priority"))?;
                    let delay = tick.delay.clamp(0, i32::from(u16::MAX)) as u16;
                    out.push(ScheduledTick {
                        block_pos: BlockPos::new(tick.x, tick.y, tick.z),
                        delay,
                        priority,
                        target_block_id: Block::from_registry_key(
                            tick.target_block
                                .strip_prefix("minecraft:")
                                .unwrap_or(&tick.target_block),
                        )
                        .unwrap_or(Block::AIR)
                        .id,
                    });
                }
                Ok(out)
            };

        Ok(ChunkData {
            blocks,
            heightmap: chunk_data.heightmaps,
            generated_biomes: chunk_data.pumpkin_biomes,
            generation: chunk_data.pumpkin_generation,
            position,
            // This chunk is read from disk, so it has not been modified
            dirty: false,
            block_ticks: parse_ticks(&chunk_data.block_ticks)?,
            fluid_ticks: parse_ticks(&chunk_data.fluid_ticks)?,
            inhabited_time: std::sync::atomic::AtomicI64::new(chunk_data.inhabited_time.max(0)),
        })
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "PascalCase")]
pub struct PaletteEntry {
    // block name
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub properties: Option<HashMap<String, String>>,
}

#[derive(Serialize, Deserialize, Debug)]
struct ChunkSection {
    #[serde(rename = "Y")]
    y: i8,
    #[serde(skip_serializing_if = "Option::is_none")]
    block_states: Option<ChunkSectionBlockStates>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
struct ChunkSectionBlockStates {
    #[serde(
        serialize_with = "nbt_long_array",
        skip_serializing_if = "Option::is_none"
    )]
    data: Option<Box<[i64]>>,
    palette: Vec<PaletteEntry>,
}

#[derive(Serialize, Deserialize, Debug)]
struct SerializedScheduledTick {
    #[serde(rename = "x")]
    x: i32,
    #[serde(rename = "y")]
    y: i32,
    #[serde(rename = "z")]
    z: i32,
    #[serde(rename = "t")]
    delay: i32,
    #[serde(rename = "p")]
    priority: i32,
    #[serde(rename = "i")]
    target_block: String,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
struct ChunkNbt {
    data_version: i32,
    #[serde(rename = "xPos")]
    x_pos: i32,
    // #[serde(rename = "yPos")]
    //y_pos: i32,
    #[serde(rename = "zPos")]
    z_pos: i32,
    status: ChunkStatus,
    #[serde(rename = "sections")]
    sections: Vec<ChunkSection>,
    heightmaps: ChunkHeightmaps,
    #[serde(rename = "block_ticks")]
    block_ticks: Vec<SerializedScheduledTick>,
    #[serde(rename = "fluid_ticks")]
    fluid_ticks: Vec<SerializedScheduledTick>,
    #[serde(default)]
    inhabited_time: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pumpkin_biomes: Vec<String>,
    #[serde(
        default,
        skip_serializing_if = "crate::chunk::GeneratedExtras::is_empty"
    )]
    pumpkin_generation: crate::chunk::GeneratedExtras,
}
