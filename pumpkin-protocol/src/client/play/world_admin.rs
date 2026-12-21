use std::io::Write;

use pumpkin_data::{
    packet::clientbound::{
        PLAY_CHUNKS_BIOMES, PLAY_DEBUG_SAMPLE, PLAY_LIGHT_UPDATE, PLAY_PING, PLAY_TAG_QUERY,
        PLAY_TICKING_STATE, PLAY_TICKING_STEP, PLAY_UPDATE_TAGS,
    },
    tag::RegistryKey,
};
use pumpkin_macros::packet;
use pumpkin_nbt::compound::NbtCompound;
use serde::Serialize;

use crate::{
    ClientPacket, VarInt,
    client::config::write_tags_payload,
    codec::bit_set::BitSet,
    ser::{NetworkWriteExt, WritingError},
};

#[derive(Serialize)]
#[packet(PLAY_PING)]
pub struct CPlayPing {
    pub id: i32,
}

#[packet(PLAY_TAG_QUERY)]
pub struct CTagQuery {
    pub transaction_id: VarInt,
    pub nbt: NbtCompound,
}

impl ClientPacket for CTagQuery {
    fn write_packet_data(&self, mut write: impl Write) -> Result<(), WritingError> {
        write.write_var_int(&self.transaction_id)?;
        let bytes = pumpkin_nbt::Nbt::new(String::new(), self.nbt.clone()).write_unnamed();
        write.write_slice(&bytes)
    }
}

#[packet(PLAY_DEBUG_SAMPLE)]
pub struct CDebugSample<'a> {
    pub samples: &'a [i64],
    pub sample_type: VarInt,
}

impl ClientPacket for CDebugSample<'_> {
    fn write_packet_data(&self, mut write: impl Write) -> Result<(), WritingError> {
        write.write_list(self.samples, |w, sample| w.write_i64_be(*sample))?;
        write.write_var_int(&self.sample_type)
    }
}

#[derive(Serialize)]
#[packet(PLAY_TICKING_STATE)]
pub struct CTickingState {
    pub tick_rate: f32,
    pub is_frozen: bool,
}

#[derive(Serialize)]
#[packet(PLAY_TICKING_STEP)]
pub struct CTickingStep {
    pub tick_steps: VarInt,
}

pub struct ChunkBiomeEntry {
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub data: Vec<u8>,
}

impl ChunkBiomeEntry {
    /// Builds single-valued biome container bytes for all subchunks in a chunk.
    pub fn from_subchunk_biomes(chunk_x: i32, chunk_z: i32, biomes: &[i32]) -> Self {
        let mut data = Vec::with_capacity(biomes.len() * 4);
        for &biome_id in biomes {
            let _ = data.write_u8_be(0);
            let _ = data.write_var_int(&VarInt(biome_id));
            let _ = data.write_var_int(&VarInt(0));
        }
        Self {
            chunk_x,
            chunk_z,
            data,
        }
    }
}

#[packet(PLAY_CHUNKS_BIOMES)]
pub struct CChunksBiomes<'a> {
    pub chunks: &'a [ChunkBiomeEntry],
}

impl ClientPacket for CChunksBiomes<'_> {
    fn write_packet_data(&self, mut write: impl Write) -> Result<(), WritingError> {
        write.write_list(self.chunks, |w, entry| {
            let packed =
                ((entry.chunk_x as u32 as u64) | ((entry.chunk_z as u32 as u64) << 32)) as i64;
            w.write_i64_be(packed)?;
            w.write_var_int(&entry.data.len().into())?;
            w.write_slice(&entry.data)
        })
    }
}

#[packet(PLAY_LIGHT_UPDATE)]
pub struct CLightUpdate {
    pub chunk_x: VarInt,
    pub chunk_z: VarInt,
    pub sky_light_mask: BitSet,
    pub block_light_mask: BitSet,
    pub empty_sky_light_mask: BitSet,
    pub empty_block_light_mask: BitSet,
    pub sky_updates: Vec<[u8; 2048]>,
    pub block_updates: Vec<[u8; 2048]>,
}

impl ClientPacket for CLightUpdate {
    fn write_packet_data(&self, mut write: impl Write) -> Result<(), WritingError> {
        write.write_var_int(&self.chunk_x)?;
        write.write_var_int(&self.chunk_z)?;
        write.write_bitset(&self.sky_light_mask)?;
        write.write_bitset(&self.block_light_mask)?;
        write.write_bitset(&self.empty_sky_light_mask)?;
        write.write_bitset(&self.empty_block_light_mask)?;
        write.write_var_int(&self.sky_updates.len().into())?;
        for section in &self.sky_updates {
            write.write_var_int(&VarInt(section.len() as i32))?;
            write.write_slice(section)?;
        }
        write.write_var_int(&self.block_updates.len().into())?;
        for section in &self.block_updates {
            write.write_var_int(&VarInt(section.len() as i32))?;
            write.write_slice(section)?;
        }
        Ok(())
    }
}

#[packet(PLAY_UPDATE_TAGS)]
pub struct CPlayUpdateTags<'a> {
    pub tags: &'a [RegistryKey],
    pub registry_id: fn(&RegistryKey, &str) -> Option<usize>,
}

impl ClientPacket for CPlayUpdateTags<'_> {
    fn write_packet_data(&self, write: impl Write) -> Result<(), WritingError> {
        write_tags_payload(self.tags, self.registry_id, write)
    }
}

#[derive(Clone)]
pub struct ChunkBlockEntity {
    pub local_x: u8,
    pub local_z: u8,
    pub y: i16,
    pub kind: VarInt,
    pub data: NbtCompound,
}
