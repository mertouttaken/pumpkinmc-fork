use pumpkin_nbt::nbt_long_array;
use pumpkin_util::math::{position::BlockPos, vector2::Vector2};
use serde::{Deserialize, Serialize};
use std::iter::repeat_with;
use thiserror::Error;

use crate::coordinates::ChunkRelativeBlockCoordinates;

pub mod format;
pub mod io;

// TODO
const WORLD_HEIGHT: usize = 384;
pub const CHUNK_AREA: usize = 16 * 16;
pub const SUBCHUNK_VOLUME: usize = CHUNK_AREA * 16;
pub const SUBCHUNKS_COUNT: usize = WORLD_HEIGHT / 16;
pub const CHUNK_VOLUME: usize = CHUNK_AREA * WORLD_HEIGHT;

#[derive(Error, Debug)]
pub enum ChunkReadingError {
    #[error("Io error: {0}")]
    IoError(std::io::ErrorKind),
    #[error("Invalid header")]
    InvalidHeader,
    #[error("Region is invalid")]
    RegionIsInvalid,
    #[error("Compression error {0}")]
    Compression(CompressionError),
    #[error("Tried to read chunk which does not exist")]
    ChunkNotExist,
    #[error("Failed to parse chunk from bytes: {0}")]
    ParsingError(ChunkParsingError),
}

#[derive(Error, Debug)]
pub enum ChunkWritingError {
    #[error("Io error: {0}")]
    IoError(std::io::ErrorKind),
    #[error("Compression error {0}")]
    Compression(CompressionError),
    #[error("Chunk serializing error: {0}")]
    ChunkSerializingError(String),
}

#[derive(Error, Debug)]
pub enum CompressionError {
    #[error("Compression scheme not recognised")]
    UnknownCompression,
    #[error("Error while working with zlib compression: {0}")]
    ZlibError(std::io::Error),
    #[error("Error while working with Gzip compression: {0}")]
    GZipError(std::io::Error),
    #[error("Error while working with LZ4 compression: {0}")]
    LZ4Error(std::io::Error),
    #[error("Error while working with zstd compression: {0}")]
    ZstdError(std::io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Ord, PartialOrd)]
#[repr(i32)]
pub enum TickPriority {
    ExtremelyHigh = -3,
    VeryHigh = -2,
    High = -1,
    Normal = 0,
    Low = 1,
    VeryLow = 2,
    ExtremelyLow = 3,
}

impl TickPriority {
    pub fn values() -> [TickPriority; 7] {
        [
            TickPriority::ExtremelyHigh,
            TickPriority::VeryHigh,
            TickPriority::High,
            TickPriority::Normal,
            TickPriority::Low,
            TickPriority::VeryLow,
            TickPriority::ExtremelyLow,
        ]
    }
}

impl TickPriority {
    pub const fn from_i32_checked(value: i32) -> Option<Self> {
        match value {
            -3 => Some(TickPriority::ExtremelyHigh),
            -2 => Some(TickPriority::VeryHigh),
            -1 => Some(TickPriority::High),
            0 => Some(TickPriority::Normal),
            1 => Some(TickPriority::Low),
            2 => Some(TickPriority::VeryLow),
            3 => Some(TickPriority::ExtremelyLow),
            _ => None,
        }
    }
}

impl From<i32> for TickPriority {
    fn from(value: i32) -> Self {
        Self::from_i32_checked(value).unwrap_or_else(|| panic!("Invalid tick priority: {}", value))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledTick {
    pub block_pos: BlockPos,
    pub delay: u16,
    pub priority: TickPriority,
    pub target_block_id: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StructureMarker {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rewarded: Vec<String>,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub kind: String,
    pub seed: i32,
    pub stage: i32,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GeneratedExtras {
    pub palette: Vec<String>,
    pub cells: Vec<i32>,
    pub markers: Vec<StructureMarker>,
}
impl GeneratedExtras {
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty() && self.markers.is_empty()
    }
}
pub struct ChunkData {
    pub generation: GeneratedExtras,
    /// See description in [`ChunkBlocks`]
    pub blocks: ChunkBlocks,
    /// See `https://minecraft.wiki/w/Heightmap` for more info
    pub heightmap: ChunkHeightmaps,
    /// One registry name per section for generated terrain. Empty on legacy chunks.
    pub generated_biomes: Vec<String>,
    pub position: Vector2<i32>,
    pub dirty: bool,
    pub block_ticks: Vec<ScheduledTick>,
    pub fluid_ticks: Vec<ScheduledTick>,
    pub inhabited_time: std::sync::atomic::AtomicI64,
}

/// Represents pure block data for a chunk.
/// Subchunks are vertical portions of a chunk. They are 16 blocks tall.
/// There are currently 24 subchunks per chunk.
///
/// A chunk can be:
/// - Homogeneous: the whole chunk is filled with one block type, like air or water.
/// - Subchunks: 24 separate subchunks are stored.
#[derive(PartialEq, Debug, Clone)]
pub enum ChunkBlocks {
    Homogeneous(u16),
    Subchunks(Box<[SubchunkBlocks; SUBCHUNKS_COUNT]>),
}

/// Borrowed view of a single 16x16x16 subchunk without allocating.
#[derive(Clone, Copy, Debug)]
pub enum SubchunkRef<'a> {
    Homogeneous(u16),
    Heterogeneous(&'a [u16; SUBCHUNK_VOLUME]),
}

/// Subchunks are vertical portions of a chunk. They are 16 blocks tall.
///
/// A subchunk can be:
/// - Homogeneous: the whole subchunk is filled with one block type, like air or water.
/// - Heterogeneous: 16^3 = 4096 individual blocks are stored.
#[derive(Clone, PartialEq, Debug)]
pub enum SubchunkBlocks {
    Homogeneous(u16),
    // The packet relies on this ordering -> leave it like this for performance
    /// Ordering: yzx (y being the most significant)
    Heterogeneous(Box<[u16; SUBCHUNK_VOLUME]>),
}

#[derive(Deserialize, Serialize, Debug, Clone)]
#[serde(rename_all = "UPPERCASE")]
pub struct ChunkHeightmaps {
    #[serde(serialize_with = "nbt_long_array")]
    motion_blocking: Box<[i64]>,
    #[serde(serialize_with = "nbt_long_array")]
    world_surface: Box<[i64]>,
}

impl ChunkHeightmaps {
    pub(crate) fn set_column(&mut self, index: usize, surface: i32, motion: i32) {
        // Protocol 769 packs seven 9-bit heights per long, relative to Y = -64.
        let shift = index % 7 * 9;
        for (table, top) in [
            (&mut self.world_surface, surface),
            (&mut self.motion_blocking, motion),
        ] {
            let word = &mut table[index / 7];
            *word = (*word & !(511_i64 << shift)) | (i64::from(top + 65) << shift);
        }
    }
}

/// The Heightmap for a completely empty chunk
impl Default for ChunkHeightmaps {
    fn default() -> Self {
        Self {
            // 0 packed into an i64 7 times.
            motion_blocking: vec![0; 37].into_boxed_slice(),
            world_surface: vec![0; 37].into_boxed_slice(),
        }
    }
}

impl SubchunkBlocks {
    #[inline]
    fn get_block_at_index(&self, index: usize) -> Option<u16> {
        match self {
            Self::Homogeneous(block) => Some(*block),
            Self::Heterogeneous(blocks) => blocks.get(index).copied(),
        }
    }

    #[inline]
    fn set_block_at_index(&mut self, index: usize, new_block: u16) {
        match self {
            Self::Homogeneous(block) => {
                if *block != new_block {
                    let mut blocks = Box::new([*block; SUBCHUNK_VOLUME]);
                    blocks[index] = new_block;
                    *self = Self::Heterogeneous(blocks);
                }
            }
            Self::Heterogeneous(blocks) => {
                blocks[index] = new_block;
                if blocks.iter().all(|b| *b == new_block) {
                    *self = Self::Homogeneous(new_block);
                }
            }
        }
    }

    /// Gets the given block in the chunk
    #[inline]
    pub fn get_block(&self, position: ChunkRelativeBlockCoordinates) -> Option<u16> {
        self.get_block_at_index(convert_index(position))
    }

    /// Sets the given block in the chunk, returning the old block
    #[inline]
    pub fn set_block(&mut self, position: ChunkRelativeBlockCoordinates, block_id: u16) {
        // TODO @LUK_ESC? update the heightmap
        self.set_block_no_heightmap_update(position, block_id)
    }

    /// Sets the given block in the chunk, returning the old block
    /// Contrary to `set_block` this does not update the heightmap.
    ///
    /// Only use this if you know you don't need to update the heightmap
    /// or if you manually set the heightmap in `empty_with_heightmap`
    #[inline]
    pub fn set_block_no_heightmap_update(
        &mut self,
        position: ChunkRelativeBlockCoordinates,
        new_block: u16,
    ) {
        self.set_block_at_index(convert_index(position), new_block);
    }

    pub fn clone_as_array(&self) -> Box<[u16; SUBCHUNK_VOLUME]> {
        match &self {
            Self::Homogeneous(block) => Box::new([*block; SUBCHUNK_VOLUME]),
            Self::Heterogeneous(blocks) => blocks.clone(),
        }
    }
}

impl ChunkBlocks {
    /// Gets the given block in the chunk
    #[inline]
    pub fn get_block(&self, position: ChunkRelativeBlockCoordinates) -> Option<u16> {
        match self {
            Self::Homogeneous(block) => Some(*block),
            Self::Subchunks(subchunks) => {
                let abs_y = position.y.get_absolute();
                let subchunk = subchunks.get((abs_y >> 4) as usize)?;
                subchunk.get_block_at_index(subchunk_index(abs_y, *position.x, *position.z))
            }
        }
    }

    /// Sets the given block in the chunk, returning the old block
    #[inline]
    pub fn set_block(&mut self, position: ChunkRelativeBlockCoordinates, block_id: u16) {
        // TODO @LUK_ESC? update the heightmap
        self.set_block_no_heightmap_update(position, block_id)
    }

    /// Sets the given block in the chunk, returning the old block
    /// Contrary to `set_block` this does not update the heightmap.
    ///
    /// Only use this if you know you don't need to update the heightmap
    /// or if you manually set the heightmap in `empty_with_heightmap`
    pub fn set_block_no_heightmap_update(
        &mut self,
        position: ChunkRelativeBlockCoordinates,
        new_block: u16,
    ) {
        let abs_y = position.y.get_absolute();
        let section = (abs_y >> 4) as usize;
        let idx = subchunk_index(abs_y, *position.x, *position.z);
        match self {
            Self::Homogeneous(block) => {
                if *block != new_block {
                    let mut subchunks = vec![SubchunkBlocks::Homogeneous(*block); SUBCHUNKS_COUNT];
                    subchunks[section].set_block_at_index(idx, new_block);
                    *self = Self::Subchunks(subchunks.try_into().unwrap());
                }
            }
            Self::Subchunks(subchunks) => {
                subchunks[section].set_block_at_index(idx, new_block);
                if subchunks
                    .iter()
                    .all(|subchunk| *subchunk == SubchunkBlocks::Homogeneous(new_block))
                {
                    *self = Self::Homogeneous(new_block)
                }
            }
        }
    }

    /// Replaces an entire subchunk section in O(1) without per-block homogeneity scans.
    pub fn set_subchunk(&mut self, section: usize, subchunk: SubchunkBlocks) {
        if section >= SUBCHUNKS_COUNT {
            return;
        }
        match self {
            Self::Homogeneous(block) => {
                if subchunk == SubchunkBlocks::Homogeneous(*block) {
                    return;
                }
                let mut subchunks = vec![SubchunkBlocks::Homogeneous(*block); SUBCHUNKS_COUNT];
                subchunks[section] = subchunk;
                *self = Self::Subchunks(subchunks.try_into().unwrap());
            }
            Self::Subchunks(subchunks) => {
                subchunks[section] = subchunk;
                if let SubchunkBlocks::Homogeneous(block) = subchunks[section]
                    && subchunks
                        .iter()
                        .all(|s| *s == SubchunkBlocks::Homogeneous(block))
                {
                    *self = Self::Homogeneous(block);
                }
            }
        }
    }

    #[inline]
    pub fn subchunk(&self, idx: usize) -> SubchunkRef<'_> {
        match self {
            Self::Homogeneous(block) => SubchunkRef::Homogeneous(*block),
            Self::Subchunks(subchunks) => match &subchunks[idx] {
                SubchunkBlocks::Homogeneous(block) => SubchunkRef::Homogeneous(*block),
                SubchunkBlocks::Heterogeneous(blocks) => SubchunkRef::Heterogeneous(blocks),
            },
        }
    }

    //TODO: Needs optimizations
    pub fn array_iter_subchunks(
        &self,
    ) -> Box<dyn Iterator<Item = Box<[u16; SUBCHUNK_VOLUME]>> + '_> {
        match self {
            Self::Homogeneous(block) => {
                Box::new(repeat_with(|| Box::new([*block; SUBCHUNK_VOLUME])).take(SUBCHUNKS_COUNT))
            }
            Self::Subchunks(subchunks) => {
                Box::new(subchunks.iter().map(|subchunk| subchunk.clone_as_array()))
            }
        }
    }
}

impl ChunkData {
    /// Gets the given block in the chunk
    pub fn get_block(&self, position: ChunkRelativeBlockCoordinates) -> Option<u16> {
        self.blocks.get_block(position)
    }

    /// Sets the given block in the chunk, returning the old block
    pub fn set_block(&mut self, position: ChunkRelativeBlockCoordinates, block_id: u16) {
        // TODO @LUK_ESC? update the heightmap
        self.set_block_no_heightmap_update(position, block_id);
    }

    /// Sets the given block in the chunk, returning the old block
    /// Contrary to `set_block` this does not update the heightmap.
    ///
    /// Only use this if you know you don't need to update the heightmap
    /// or if you manually set the heightmap in `empty_with_heightmap`
    pub fn set_block_no_heightmap_update(
        &mut self,
        position: ChunkRelativeBlockCoordinates,
        block: u16,
    ) {
        if !self.generation.markers.is_empty() && self.blocks.get_block(position) != Some(block) {
            self.generation.markers.retain(|m| {
                m.x & 15 != i32::from(*position.x)
                    || m.z & 15 != i32::from(*position.z)
                    || m.y != i32::from(position.y.get_absolute()) - 64
            });
        }
        self.blocks.set_block_no_heightmap_update(position, block);
    }

    /// Rebuild the two client height maps from the transmitted section range.
    /// Storage uses a -64 base even for dimensions starting at zero.
    pub fn wire_heightmaps(&self, sections: std::ops::Range<usize>) -> ChunkHeightmaps {
        use crate::block::registry::{collision_shapes, get_state_by_state_id};
        let mut out = ChunkHeightmaps::default();
        let mut top = [-65; 256];
        let mut done = [false; 256];
        let mut left = 256;
        for section in sections.clone().rev() {
            let part = self.blocks.subchunk(section);
            if matches!(&part, SubchunkRef::Homogeneous(0)) {
                continue;
            }
            for col in 0..256 {
                if done[col] {
                    continue;
                }
                for y in (0..16).rev() {
                    let id = match &part {
                        SubchunkRef::Homogeneous(id) => *id,
                        SubchunkRef::Heterogeneous(data) => data[y * 256 + col],
                    };
                    if id == 0 {
                        continue;
                    }
                    let Some(state) = get_state_by_state_id(id) else {
                        continue;
                    };
                    if state.air {
                        continue;
                    }
                    let h = ((section - sections.start) * 16 + y) as i32 - 64;
                    if top[col] == -65 {
                        top[col] = h
                    }
                    if state.is_solid
                        || state.is_liquid
                        || !collision_shapes(id).unwrap_or_default().is_empty()
                    {
                        out.set_column(col, top[col], h);
                        done[col] = true;
                        left -= 1;
                        break;
                    }
                }
            }
            if left == 0 {
                break;
            }
        }
        for i in 0..256 {
            if !done[i] {
                out.set_column(i, top[i], -65);
            }
        }
        out
    }
}
#[derive(Error, Debug)]
pub enum ChunkParsingError {
    #[error("Failed reading chunk status {0}")]
    FailedReadStatus(pumpkin_nbt::Error),
    #[error("The chunk isn't generated yet")]
    ChunkNotGenerated,
    #[error("Error deserializing chunk: {0}")]
    ErrorDeserializingChunk(String),
}

#[inline]
fn subchunk_index(abs_y: u16, x: u8, z: u8) -> usize {
    (usize::from(abs_y) & 15) * CHUNK_AREA + usize::from(z) * 16 + usize::from(x)
}

#[inline]
fn convert_index(index: ChunkRelativeBlockCoordinates) -> usize {
    subchunk_index(index.y.get_absolute(), *index.x, *index.z)
}
#[derive(Error, Debug)]
pub enum ChunkSerializingError {
    #[error("Error serializing chunk: {0}")]
    ErrorSerializingChunk(pumpkin_nbt::Error),
}
