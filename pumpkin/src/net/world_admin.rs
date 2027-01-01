use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, atomic::Ordering::Relaxed};
use std::time::Instant;
use std::{fs, io};

use pumpkin_data::tag::RegistryKey;
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_protocol::{
    client::play::{
        CBlockEntityData, CChangeDifficulty, CChunksBiomes, CPlayPing, CPlayUpdateTags, CTagQuery,
        ChunkBiomeEntry, ChunkBlockEntity, MetaDataType, Metadata,
    },
    codec::var_int::VarInt,
    ser::{NetworkReadExt, ReadingError},
};
use pumpkin_util::{
    GameMode, PermissionLvl,
    math::{position::BlockPos, vector2::Vector2},
};
use pumpkin_world::{
    block::registry::{get_block, get_state_by_state_id},
    chunk::SUBCHUNKS_COUNT,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const ADMIN_FILE: &str = "pumpkin-admin-v1.json";

use crate::{
    entity::player::Player,
    plugin::{emit, gameplay::PlayerPongEvent},
    world::{BlockFlags, World},
};

#[derive(Clone, Serialize, Deserialize)]
pub enum AdminBlockData {
    Command {
        command: String,
        mode: i32,
        track_output: bool,
        conditional: bool,
        automatic: bool,
    },
    Jigsaw {
        name: String,
        target: String,
        pool: String,
        final_state: String,
        joint: String,
        selection_priority: i32,
        placement_priority: i32,
    },
    Structure {
        mode: i32,
        name: String,
        offset: (i8, i8, i8),
        size: (u8, u8, u8),
        mirror: i32,
        rotation: i32,
        metadata: String,
        integrity: f32,
        seed: i64,
        ignore_entities: bool,
        show_air: bool,
        show_bounding_box: bool,
        strict: bool,
    },
}

impl AdminBlockData {
    pub fn to_nbt(&self, pos: BlockPos) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        nbt.put_int("x", pos.0.x);
        nbt.put_int("y", pos.0.y);
        nbt.put_int("z", pos.0.z);
        match self {
            Self::Command {
                command,
                track_output,
                automatic,
                ..
            } => {
                nbt.put_string("id", "minecraft:command_block".to_string());
                nbt.put_string("Command", command.clone());
                nbt.put_byte("TrackOutput", i8::from(*track_output));
                nbt.put_byte("auto", i8::from(*automatic));
                nbt.put_int("SuccessCount", 0);
            }
            Self::Jigsaw {
                name,
                target,
                pool,
                final_state,
                joint,
                selection_priority,
                placement_priority,
            } => {
                nbt.put_string("id", "minecraft:jigsaw".to_string());
                nbt.put_string("name", name.clone());
                nbt.put_string("target", target.clone());
                nbt.put_string("pool", pool.clone());
                nbt.put_string("final_state", final_state.clone());
                nbt.put_string("joint", joint.clone());
                nbt.put_int("selection_priority", *selection_priority);
                nbt.put_int("placement_priority", *placement_priority);
            }
            Self::Structure {
                mode,
                name,
                offset,
                size,
                mirror,
                rotation,
                metadata,
                integrity,
                seed,
                ignore_entities,
                show_air,
                show_bounding_box,
                strict,
            } => {
                let mode_str = match mode {
                    0 => "SAVE",
                    1 => "LOAD",
                    2 => "CORNER",
                    _ => "DATA",
                };
                let mirror_str = match mirror {
                    1 => "LEFT_RIGHT",
                    2 => "FRONT_BACK",
                    _ => "NONE",
                };
                let rot_str = match rotation {
                    1 => "CLOCKWISE_90",
                    2 => "CLOCKWISE_180",
                    3 => "COUNTERCLOCKWISE_90",
                    _ => "NONE",
                };
                nbt.put_string("id", "minecraft:structure_block".to_string());
                nbt.put_string("mode", mode_str.to_string());
                nbt.put_string("name", name.clone());
                nbt.put_int("posX", i32::from(offset.0));
                nbt.put_int("posY", i32::from(offset.1));
                nbt.put_int("posZ", i32::from(offset.2));
                nbt.put_int("sizeX", i32::from(size.0));
                nbt.put_int("sizeY", i32::from(size.1));
                nbt.put_int("sizeZ", i32::from(size.2));
                nbt.put_string("mirror", mirror_str.to_string());
                nbt.put_string("rotation", rot_str.to_string());
                nbt.put_string("metadata", metadata.clone());
                nbt.put_float("integrity", *integrity);
                nbt.put_long("seed", *seed);
                nbt.put_byte("ignoreEntities", i8::from(*ignore_entities));
                nbt.put_byte("showair", i8::from(*show_air));
                nbt.put_byte("showboundingbox", i8::from(*show_bounding_box));
                nbt.put_byte("strict", i8::from(*strict));
            }
        }
        nbt
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct SavedWorldAdmin {
    blocks: Vec<([i32; 3], AdminBlockData)>,
    command_minecarts: Vec<(Uuid, String, bool)>,
    chunk_biomes: Vec<([i32; 2], Vec<i32>)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    command_storage: Vec<(String, Vec<u8>)>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    imported_vanilla_storage: bool,
}

#[derive(Default)]
pub struct WorldAdminState {
    pub blocks: HashMap<BlockPos, AdminBlockData>,
    pub command_minecarts: HashMap<Uuid, (String, bool)>,
    pub chunk_biomes: HashMap<Vector2<i32>, [i32; SUBCHUNKS_COUNT]>,
    command_storage: std::collections::BTreeMap<String, NbtCompound>,
    imported_vanilla_storage: bool,
    failed: bool,
}

fn valid_namespace(ns: &str) -> bool {
    !ns.is_empty()
        && ns.len() <= 64
        && ns
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.'))
}

fn valid_storage_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 192
        && path
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.' | b'/'))
}

fn normalize_storage_id(id: &str) -> Option<String> {
    if id.len() > 256 {
        return None;
    }
    let (ns, path) = match id.split_once(':') {
        Some((ns, path)) => (ns, path),
        None => ("minecraft", id),
    };
    (ns.len() + 1 + path.len() <= 256 && valid_namespace(ns) && valid_storage_path(path))
        .then(|| format!("{ns}:{path}"))
}

impl WorldAdminState {
    pub fn failed() -> Self {
        Self {
            failed: true,
            ..Self::default()
        }
    }

    pub fn get_command_storage(&self, id: &str) -> Option<&NbtCompound> {
        let key = normalize_storage_id(id)?;
        self.command_storage.get(&key)
    }

    pub fn set_command_storage(&mut self, id: &str, value: NbtCompound) -> bool {
        if self.failed {
            return false;
        }
        let Some(key) = normalize_storage_id(id) else {
            return false;
        };
        if value.child_tags.is_empty() {
            self.command_storage.remove(&key);
            return true;
        }
        if !self.command_storage.contains_key(&key) && self.command_storage.len() >= 4096 {
            return false;
        }
        let encoded = pumpkin_nbt::Nbt::new(String::new(), value.clone()).write_unnamed();
        if encoded.len() > 65536
            || pumpkin_nbt::nbt_compress::read_storage_compound(&encoded, false).is_err()
        {
            return false;
        }
        self.command_storage.insert(key, value);
        true
    }

    pub fn command_storage_keys(&self) -> impl Iterator<Item = &str> {
        self.command_storage.keys().map(String::as_str)
    }

    fn import_vanilla_command_storage(&mut self, world_path: &Path) {
        if self.imported_vanilla_storage {
            return;
        }
        // Import as a unit. A partial import must not set the one-time marker,
        // nor resurrect a deleted entry during a later retry.
        if let Err(err) = self.try_import_storage(world_path) {
            log::warn!("Vanilla command storage import deferred: {err}");
        }
    }

    fn try_import_storage(&mut self, world_path: &Path) -> io::Result<()> {
        let dir = world_path.join("data");
        let entries = match fs::read_dir(dir) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
            entries => entries?,
        };
        let mut pending = std::collections::BTreeMap::new();
        let mut found = false;
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid or oversized command storage",
            )
        };
        for entry in entries {
            let entry = entry?;
            let filename = entry.file_name();
            let Some(ns) = filename
                .to_str()
                .and_then(|s| s.strip_prefix("command_storage_"))
                .and_then(|s| s.strip_suffix(".dat"))
            else {
                continue;
            };
            if !entry.file_type()?.is_file() || !valid_namespace(ns) {
                continue;
            }
            if entry.metadata()?.len() > 4 * 1024 * 1024 {
                return Err(invalid());
            }
            let bytes = fs::read(entry.path())?;
            let root = pumpkin_nbt::nbt_compress::read_storage_compound(&bytes, true)?;
            let contents = root
                .get_compound("data")
                .and_then(|data| data.get_compound("contents"))
                .ok_or_else(invalid)?;
            found = true;
            for (path, tag) in &contents.child_tags {
                let key = normalize_storage_id(&format!("{ns}:{path}")).ok_or_else(invalid)?;
                let NbtTag::Compound(value) = tag else {
                    return Err(invalid());
                };
                if value.child_tags.is_empty() || self.command_storage.contains_key(&key) {
                    continue;
                }
                if self.command_storage.len() + pending.len() >= 4096
                    || pumpkin_nbt::Nbt::new(String::new(), value.clone())
                        .write_unnamed()
                        .len()
                        > 65536
                {
                    return Err(invalid());
                }
                pending.insert(key, value.clone());
            }
        }
        self.command_storage.extend(pending);
        self.imported_vanilla_storage = found;
        Ok(())
    }

    pub fn load(world_path: &Path) -> io::Result<Self> {
        let path = world_path.join(ADMIN_FILE);
        let mut state = Self::default();
        match fs::read(&path) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                state.import_vanilla_command_storage(world_path);
                return Ok(state);
            }
            Err(err) => return Err(err),
            Ok(data) => {
                let saved: SavedWorldAdmin = serde_json::from_slice(&data)?;
                state.imported_vanilla_storage = saved.imported_vanilla_storage;
                for ([x, y, z], block_data) in saved.blocks {
                    state.blocks.insert(BlockPos::new(x, y, z), block_data);
                }
                for (uuid, cmd, track) in saved.command_minecarts {
                    state.command_minecarts.insert(uuid, (cmd, track));
                }
                for ([cx, cz], biomes) in saved.chunk_biomes {
                    let sections = <[i32; SUBCHUNKS_COUNT]>::try_from(biomes).map_err(|_| {
                        io::Error::new(io::ErrorKind::InvalidData, "Invalid biome section count")
                    })?;
                    state.chunk_biomes.insert(Vector2::new(cx, cz), sections);
                }
                if saved.command_storage.len() > 4096 {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Too many command storage entries",
                    ));
                }
                let mut seen = std::collections::HashSet::new();
                for (key, raw) in saved.command_storage {
                    let Some(normalized) = normalize_storage_id(&key) else {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "Invalid command storage identifier",
                        ));
                    };
                    if raw.len() > 65536 {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "Oversized command storage compound",
                        ));
                    }
                    if !seen.insert(normalized.clone()) {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "Duplicate command storage key",
                        ));
                    }
                    let compound = pumpkin_nbt::nbt_compress::read_storage_compound(&raw, false)?;
                    if !compound.child_tags.is_empty() {
                        state.command_storage.insert(normalized, compound);
                    }
                }
                if !state.imported_vanilla_storage {
                    state.import_vanilla_command_storage(world_path);
                }
            }
        }
        Ok(state)
    }

    pub(crate) fn encode_for_save(&self) -> io::Result<Option<Vec<u8>>> {
        if self.failed {
            return Err(io::Error::other(
                "Refusing to overwrite unreadable world admin state",
            ));
        }
        if self.blocks.is_empty()
            && self.command_minecarts.is_empty()
            && self.chunk_biomes.is_empty()
            && self.command_storage.is_empty()
            && !self.imported_vanilla_storage
        {
            return Ok(None);
        }
        let saved = SavedWorldAdmin {
            blocks: self
                .blocks
                .iter()
                .map(|(pos, data)| ([pos.0.x, pos.0.y, pos.0.z], data.clone()))
                .collect(),
            command_minecarts: self
                .command_minecarts
                .iter()
                .map(|(&uuid, (cmd, track))| (uuid, cmd.clone(), *track))
                .collect(),
            chunk_biomes: self
                .chunk_biomes
                .iter()
                .map(|(pos, sections)| ([pos.x, pos.z], sections.to_vec()))
                .collect(),
            command_storage: self
                .command_storage
                .iter()
                .filter(|(_, tag)| !tag.child_tags.is_empty())
                .map(|(id, tag)| {
                    let mut buf = Vec::new();
                    let mut writer = pumpkin_nbt::serializer::WriteAdaptor::new(&mut buf);
                    writer
                        .write_u8_be(pumpkin_nbt::COMPOUND_ID)
                        .map_err(io::Error::other)?;
                    tag.serialize_content(&mut writer)
                        .map_err(io::Error::other)?;
                    Ok((id.clone(), buf))
                })
                .collect::<io::Result<Vec<_>>>()?,
            imported_vanilla_storage: self.imported_vanilla_storage,
        };
        Ok(Some(serde_json::to_vec(&saved)?))
    }

    pub(crate) fn write_saved(world_path: &Path, encoded: Option<&[u8]>) -> io::Result<()> {
        let path = world_path.join(ADMIN_FILE);
        match encoded {
            None => {
                if path.exists() {
                    fs::remove_file(path)?;
                }
                Ok(())
            }
            Some(bytes) => pumpkin_world::data::write_bytes_atomic(&path, bytes),
        }
    }

    pub fn save(&self, world_path: &Path) -> io::Result<()> {
        let encoded = self.encode_for_save()?;
        Self::write_saved(world_path, encoded.as_deref())
    }
}

fn invalid() -> ReadingError {
    ReadingError::Message("Invalid world/admin packet fields".into())
}

fn is_op_level_two(player: &Player) -> bool {
    player.permission_lvl.load() >= PermissionLvl::Two
}

fn is_admin_editor(player: &Player) -> bool {
    is_op_level_two(player) && player.gamemode.load() == GameMode::Creative
}

fn in_world_y(pos: BlockPos) -> bool {
    (-64..320).contains(&pos.0.y)
}

impl World {
    pub fn chunk_block_entities(
        &self,
        chunk_pos: Vector2<i32>,
        chunk: &pumpkin_world::chunk::ChunkData,
        admin_entries: &[(BlockPos, AdminBlockData)],
    ) -> Vec<ChunkBlockEntity> {
        let devices = self.devices.chunk_entities(chunk_pos);
        if devices.is_empty() && admin_entries.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(devices.len() + admin_entries.len());
        for (pos, name, data) in devices {
            let rel = pumpkin_world::coordinates::ChunkRelativeBlockCoordinates::from(
                pos.chunk_and_chunk_relative_position().1,
            );
            if let Some(state_id) = chunk.blocks.get_block(rel)
                && let Some((block, state)) =
                    pumpkin_world::block::registry::get_block_and_state_by_state_id(state_id)
                && block.name == name
                && let Some(kind) = state.block_entity_type
            {
                out.push(ChunkBlockEntity {
                    local_x: (pos.0.x & 15) as u8,
                    local_z: (pos.0.z & 15) as u8,
                    y: pos.0.y as i16,
                    kind: VarInt(kind as i32),
                    data,
                });
            }
        }
        for (pos, data) in admin_entries {
            let rel = pumpkin_world::coordinates::ChunkRelativeBlockCoordinates::from(
                pos.chunk_and_chunk_relative_position().1,
            );
            if let Some(state_id) = chunk.blocks.get_block(rel)
                && let Some(state) = pumpkin_world::block::registry::get_state_by_state_id(state_id)
                && let Some(kind) = state.block_entity_type
            {
                out.push(ChunkBlockEntity {
                    local_x: (pos.0.x & 15) as u8,
                    local_z: (pos.0.z & 15) as u8,
                    y: pos.0.y as i16,
                    kind: VarInt(kind as i32),
                    data: data.to_nbt(*pos),
                });
            }
        }
        out
    }

    pub async fn set_chunk_biome(&self, chunk_pos: Vector2<i32>, biome_id: i32) {
        let sections = [biome_id; SUBCHUNKS_COUNT];
        self.admin
            .write()
            .await
            .chunk_biomes
            .insert(chunk_pos, sections);
        self.invalidate_chunk_cache(chunk_pos);
        let entry = ChunkBiomeEntry::from_subchunk_biomes(
            chunk_pos.x,
            chunk_pos.z,
            if self.compact_dimension() {
                &sections[4..20]
            } else {
                &sections[..]
            },
        );
        self.broadcast_packet_all(&CChunksBiomes { chunks: &[entry] })
            .await;
    }

    pub async fn send_light_update(&self, chunk_pos: Vector2<i32>) {
        let players: Vec<Arc<Player>> = self.players.read().await.values().cloned().collect();
        if players.is_empty() {
            return;
        }
        self.send_light_update_to(chunk_pos, &players).await;
    }

    pub(crate) async fn send_light_update_to(
        &self,
        chunk_pos: Vector2<i32>,
        players: &[Arc<Player>],
    ) {
        let mut inline: [Option<&Arc<Player>>; 4] = [None; 4];
        let mut inline_len = 0usize;
        let mut overflow: Vec<&Arc<Player>> = Vec::new();
        for player in players {
            if player
                .watched_section
                .load()
                .is_within_distance(chunk_pos.x, chunk_pos.z)
            {
                if inline_len < inline.len() {
                    inline[inline_len] = Some(player);
                    inline_len += 1;
                } else {
                    overflow.push(player);
                }
            }
        }
        if inline_len == 0 {
            return;
        }
        let Some(chunk_arc) = self
            .level
            .try_get_chunk(chunk_pos)
            .map(|c| c.value().clone())
        else {
            return;
        };
        let packet = {
            let guards = self.light_neighborhood(chunk_pos, &chunk_arc).read().await;
            let (center, neighbors) = guards.parts();
            pumpkin_protocol::client::play::chunk_light_packet_with_neighbors(center, neighbors)
                .for_dimension(self.compact_dimension())
        };
        let mut buf = Vec::with_capacity(2048);
        if let Err(err) = pumpkin_protocol::ClientPacket::write(&packet, &mut buf) {
            log::error!("Failed to serialize CLightUpdate: {err}");
            return;
        }
        let data: bytes::Bytes = buf.into();
        if inline_len == 1 {
            inline[0].unwrap().client.enqueue_packet_data(data).await;
            return;
        }
        for player in inline.into_iter().take(inline_len).flatten() {
            player.client.enqueue_packet_data(data.clone()).await;
        }
        for player in overflow {
            player.client.enqueue_packet_data(data.clone()).await;
        }
    }

    async fn block_entity_nbt(&self, pos: BlockPos) -> NbtCompound {
        if let Some(admin) = self.admin.read().await.blocks.get(&pos).cloned() {
            return admin.to_nbt(pos);
        }
        let mut nbt = NbtCompound::new();
        if let Ok(block) = self.get_block(&pos).await {
            nbt.put_int("x", pos.0.x);
            nbt.put_int("y", pos.0.y);
            nbt.put_int("z", pos.0.z);
            nbt.put_string("id", format!("minecraft:{}", block.name));
        }
        nbt
    }
}

impl Player {
    pub async fn send_play_ping(&self) -> i32 {
        let id = rand::random::<i32>();
        *self.pending_play_ping.lock().await = Some((id, Instant::now()));
        self.client.enqueue_packet(&CPlayPing { id }).await;
        id
    }

    pub async fn send_play_tags(&self) {
        let tags = [
            RegistryKey::Block,
            RegistryKey::Fluid,
            RegistryKey::Item,
            RegistryKey::EntityType,
            RegistryKey::Enchantment,
            RegistryKey::BannerPattern,
        ];
        self.client
            .enqueue_packet(&CPlayUpdateTags {
                tags: &tags,
                registry_id: super::dynamic_tag_id,
            })
            .await;
    }

    pub(crate) async fn handle_play_pong(
        self: &Arc<Self>,
        mut payload: &[u8],
    ) -> Result<(), ReadingError> {
        let id = payload.get_i32_be()?;
        if !payload.is_empty() {
            return Err(invalid());
        }
        {
            let mut pending = self.pending_play_ping.lock().await;
            if let Some((expected, sent_at)) = *pending
                && expected == id
            {
                *pending = None;
                let rtt = sent_at.elapsed().as_millis().min(i32::MAX as u128) as i32;
                self.play_ping_ms.store(rtt, Relaxed);
            }
        }
        emit(PlayerPongEvent {
            player: self.clone(),
            id,
        })
        .await;
        Ok(())
    }

    pub(crate) async fn handle_change_difficulty(
        &self,
        mut payload: &[u8],
    ) -> Result<(), ReadingError> {
        let difficulty = payload.get_u8_be()?;
        if !payload.is_empty() || difficulty > 3 {
            return Err(invalid());
        }
        if !is_op_level_two(self) {
            return Ok(());
        }
        let world = self.world().await;
        if world.difficulty_locked.load(Relaxed) {
            return Ok(());
        }
        world.difficulty.store(difficulty, Relaxed);
        world
            .broadcast_packet_all(&CChangeDifficulty::new(difficulty, false))
            .await;
        Ok(())
    }

    pub(crate) async fn handle_lock_difficulty(
        &self,
        mut payload: &[u8],
    ) -> Result<(), ReadingError> {
        let locked = payload.get_bool()?;
        if !payload.is_empty() {
            return Err(invalid());
        }
        if !is_op_level_two(self) {
            return Ok(());
        }
        let world = self.world().await;
        world.difficulty_locked.store(locked, Relaxed);
        let diff = world.difficulty.load(Relaxed);
        world
            .broadcast_packet_all(&CChangeDifficulty::new(diff, locked))
            .await;
        Ok(())
    }

    pub(crate) async fn handle_debug_sample_subscription(
        &self,
        mut payload: &[u8],
    ) -> Result<(), ReadingError> {
        let sample_type = payload.get_var_int()?.0;
        if !payload.is_empty() || sample_type != 0 {
            return Err(invalid());
        }
        if is_op_level_two(self) {
            self.debug_sample_subscribed.store(true, Relaxed);
        }
        Ok(())
    }

    pub(crate) async fn handle_block_entity_tag_query(
        &self,
        mut payload: &[u8],
    ) -> Result<(), ReadingError> {
        let transaction_id = payload.get_var_int()?;
        let pos = BlockPos::from_i64(payload.get_i64_be()?);
        if !payload.is_empty() {
            return Err(invalid());
        }
        if !is_op_level_two(self) || !in_world_y(pos) {
            return Ok(());
        }
        let world = self.world().await;
        if !world.worldborder.lock().await.contains_block(&pos) {
            return Ok(());
        }
        let nbt = world.block_entity_nbt(pos).await;
        self.client
            .enqueue_packet(&CTagQuery {
                transaction_id,
                nbt,
            })
            .await;
        Ok(())
    }

    pub(crate) async fn handle_entity_tag_query(
        &self,
        mut payload: &[u8],
    ) -> Result<(), ReadingError> {
        let transaction_id = payload.get_var_int()?;
        let entity_id = payload.get_var_int()?.0;
        if !payload.is_empty() {
            return Err(invalid());
        }
        if !is_op_level_two(self) {
            return Ok(());
        }
        let world = self.world().await;
        let mut nbt = NbtCompound::new();
        if let Some(target_player) = world.get_player_by_id(entity_id).await {
            let e = &target_player.living_entity.entity;
            let pos = e.pos.load();
            nbt.put_string("id", "minecraft:player".to_string());
            nbt.put_string("Name", target_player.gameprofile.name.clone());
            nbt.put(
                "Pos",
                NbtTag::List(Box::new([
                    NbtTag::Double(pos.x),
                    NbtTag::Double(pos.y),
                    NbtTag::Double(pos.z),
                ])),
            );
            nbt.put_float("Health", target_player.living_entity.health.load());
        } else if let Some(target) = world.get_entity_by_id(entity_id).await {
            let e = target.get_entity();
            let pos = e.pos.load();
            nbt.put_string("id", format!("minecraft:{}", e.entity_type.resource_name));
            nbt.put(
                "Pos",
                NbtTag::List(Box::new([
                    NbtTag::Double(pos.x),
                    NbtTag::Double(pos.y),
                    NbtTag::Double(pos.z),
                ])),
            );
            nbt.put_byte("OnGround", i8::from(e.on_ground.load(Relaxed)));
            if let Some(living) = target.get_living_entity() {
                nbt.put_float("Health", living.health.load());
            }
            if let Some((cmd, track)) = world
                .admin
                .read()
                .await
                .command_minecarts
                .get(&e.entity_uuid)
                .cloned()
            {
                nbt.put_string("Command", cmd);
                nbt.put_byte("TrackOutput", i8::from(track));
            }
        }
        self.client
            .enqueue_packet(&CTagQuery {
                transaction_id,
                nbt,
            })
            .await;
        Ok(())
    }

    pub(crate) async fn handle_set_command_block(
        &self,
        mut payload: &[u8],
    ) -> Result<(), ReadingError> {
        let pos = BlockPos::from_i64(payload.get_i64_be()?);
        let command = payload.get_string_bounded(32767)?;
        let mode = payload.get_var_int()?.0;
        let flags = payload.get_u8_be()?;
        if !payload.is_empty() || !(0..=2).contains(&mode) {
            return Err(invalid());
        }
        if !is_admin_editor(self) || !in_world_y(pos) {
            return Ok(());
        }
        let world = self.world().await;
        if !world.worldborder.lock().await.contains_block(&pos) {
            return Ok(());
        }
        let Ok((block, state)) = world.get_block_and_block_state(&pos).await else {
            return Ok(());
        };
        if !matches!(
            block.name,
            "command_block" | "repeating_command_block" | "chain_command_block"
        ) {
            return Ok(());
        }
        let data = AdminBlockData::Command {
            command,
            mode,
            track_output: flags & 0x01 != 0,
            conditional: flags & 0x02 != 0,
            automatic: flags & 0x04 != 0,
        };
        let nbt = data.to_nbt(pos);
        world.admin.write().await.blocks.insert(pos, data);
        world.invalidate_chunk_cache(pos.chunk_and_chunk_relative_position().0);
        if let Some(kind) = state.block_entity_type {
            let raw = pumpkin_nbt::Nbt::new(String::new(), nbt).write_unnamed();
            world
                .broadcast_packet_all(&CBlockEntityData::new(
                    pos,
                    VarInt(kind as i32),
                    raw.to_vec().into_boxed_slice(),
                ))
                .await;
        }
        Ok(())
    }

    pub(crate) async fn handle_set_command_minecart(
        &self,
        mut payload: &[u8],
    ) -> Result<(), ReadingError> {
        let entity_id = payload.get_var_int()?.0;
        let command = payload.get_string_bounded(32767)?;
        let track_output = payload.get_bool()?;
        if !payload.is_empty() {
            return Err(invalid());
        }
        if !is_admin_editor(self) {
            return Ok(());
        }
        let world = self.world().await;
        let Some(target) = world.get_entity_by_id(entity_id).await else {
            return Ok(());
        };
        let e = target.get_entity();
        if e.entity_type.resource_name != "command_block_minecart" {
            return Ok(());
        }
        {
            // Removal takes the entity lock before clearing admin state.
            let entities = world.entities.read().await;
            if !entities
                .get(&e.entity_uuid)
                .is_some_and(|t| t.get_entity().entity_id == entity_id)
            {
                return Ok(());
            }
            let mut admin = world.admin.write().await;
            if admin.failed {
                return Ok(());
            }
            admin
                .command_minecarts
                .insert(e.entity_uuid, (command.clone(), track_output));
        }
        e.send_meta_data(&[Metadata::new(14, MetaDataType::String, command)])
            .await;
        Ok(())
    }

    pub(crate) async fn handle_set_jigsaw_block(
        &self,
        mut payload: &[u8],
    ) -> Result<(), ReadingError> {
        let pos = BlockPos::from_i64(payload.get_i64_be()?);
        let name = payload.get_string_bounded(32767)?;
        let target = payload.get_string_bounded(32767)?;
        let pool = payload.get_string_bounded(32767)?;
        let final_state = payload.get_string_bounded(32767)?;
        let joint = payload.get_string_bounded(32)?;
        let selection_priority = payload.get_var_int()?.0;
        let placement_priority = payload.get_var_int()?.0;
        if !payload.is_empty() || !matches!(joint.as_str(), "rollable" | "aligned") {
            return Err(invalid());
        }
        if !is_admin_editor(self) || !in_world_y(pos) {
            return Ok(());
        }
        let world = self.world().await;
        if !world.worldborder.lock().await.contains_block(&pos) {
            return Ok(());
        }
        let Ok((block, state)) = world.get_block_and_block_state(&pos).await else {
            return Ok(());
        };
        if block.name != "jigsaw" {
            return Ok(());
        }
        let data = AdminBlockData::Jigsaw {
            name,
            target,
            pool,
            final_state,
            joint,
            selection_priority,
            placement_priority,
        };
        let nbt = data.to_nbt(pos);
        world.admin.write().await.blocks.insert(pos, data);
        world.invalidate_chunk_cache(pos.chunk_and_chunk_relative_position().0);
        if let Some(kind) = state.block_entity_type {
            let raw = pumpkin_nbt::Nbt::new(String::new(), nbt).write_unnamed();
            world
                .broadcast_packet_all(&CBlockEntityData::new(
                    pos,
                    VarInt(kind as i32),
                    raw.to_vec().into_boxed_slice(),
                ))
                .await;
        }
        Ok(())
    }

    pub(crate) async fn handle_jigsaw_generate(
        &self,
        mut payload: &[u8],
    ) -> Result<(), ReadingError> {
        let pos = BlockPos::from_i64(payload.get_i64_be()?);
        let levels = payload.get_var_int()?.0;
        let keep_jigsaws = payload.get_bool()?;
        if !payload.is_empty() || !(0..=20).contains(&levels) {
            return Err(invalid());
        }
        if !is_admin_editor(self) || !in_world_y(pos) {
            return Ok(());
        }
        let world = self.world().await;
        if !world.worldborder.lock().await.contains_block(&pos) {
            return Ok(());
        }
        let Ok(block) = world.get_block(&pos).await else {
            return Ok(());
        };
        if block.name != "jigsaw" {
            return Ok(());
        }
        let stored = world.admin.read().await.blocks.get(&pos).cloned();
        if let Some(AdminBlockData::Jigsaw { final_state, .. }) = stored
            && levels == 0
            && !keep_jigsaws
        {
            let key = final_state.split('[').next().unwrap_or("minecraft:air");
            if let Some(replacement) = get_block(key) {
                world
                    .set_block_state(&pos, replacement.default_state_id, BlockFlags::NOTIFY_ALL)
                    .await;
                world.admin.write().await.blocks.remove(&pos);
                world.invalidate_chunk_cache(pos.chunk_and_chunk_relative_position().0);
            }
        }
        Ok(())
    }

    pub(crate) async fn handle_set_structure_block(
        &self,
        mut payload: &[u8],
    ) -> Result<(), ReadingError> {
        let pos = BlockPos::from_i64(payload.get_i64_be()?);
        let update_type = payload.get_var_int()?.0;
        let mode = payload.get_var_int()?.0;
        let name = payload.get_string_bounded(32767)?;
        let offset_x = payload.get_i8_be()?.clamp(-48, 48);
        let offset_y = payload.get_i8_be()?.clamp(-48, 48);
        let offset_z = payload.get_i8_be()?.clamp(-48, 48);
        let size_x = payload.get_u8_be()?.min(48);
        let size_y = payload.get_u8_be()?.min(48);
        let size_z = payload.get_u8_be()?.min(48);
        let mirror = payload.get_var_int()?.0;
        let rotation = payload.get_var_int()?.0;
        let metadata = payload.get_string_bounded(128)?;
        let integrity = payload.get_f32_be()?;
        let seed = payload.get_var_long()?.0;
        let flags = payload.get_u8_be()?;
        if !payload.is_empty()
            || !(0..=3).contains(&update_type)
            || !(0..=3).contains(&mode)
            || !(0..=2).contains(&mirror)
            || !(0..=3).contains(&rotation)
            || !integrity.is_finite()
        {
            return Err(invalid());
        }
        if !is_admin_editor(self) || !in_world_y(pos) {
            return Ok(());
        }
        let world = self.world().await;
        if !world.worldborder.lock().await.contains_block(&pos) {
            return Ok(());
        }
        let Ok((block, state)) = world.get_block_and_block_state(&pos).await else {
            return Ok(());
        };
        if block.name != "structure_block" {
            return Ok(());
        }
        let data = AdminBlockData::Structure {
            mode,
            name,
            offset: (offset_x, offset_y, offset_z),
            size: (size_x, size_y, size_z),
            mirror,
            rotation,
            metadata,
            integrity: integrity.clamp(0.0, 1.0),
            seed,
            ignore_entities: flags & 0x01 != 0,
            show_air: flags & 0x02 != 0,
            show_bounding_box: flags & 0x04 != 0,
            strict: flags & 0x08 != 0,
        };
        let nbt = data.to_nbt(pos);
        world.admin.write().await.blocks.insert(pos, data);
        world.invalidate_chunk_cache(pos.chunk_and_chunk_relative_position().0);
        if let Some(kind) = state.block_entity_type {
            let raw = pumpkin_nbt::Nbt::new(String::new(), nbt).write_unnamed();
            world
                .broadcast_packet_all(&CBlockEntityData::new(
                    pos,
                    VarInt(kind as i32),
                    raw.to_vec().into_boxed_slice(),
                ))
                .await;
        }
        Ok(())
    }
}

pub(crate) fn is_breakable_state(state_id: u16) -> bool {
    get_state_by_state_id(state_id).is_some_and(|s| s.hardness >= 0.0)
}
