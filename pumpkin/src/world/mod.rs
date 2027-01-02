use std::{
    collections::HashMap,
    sync::{Arc, atomic::Ordering},
};

mod block_group;
mod bubbles;
pub mod chunker;
mod container_registry;
pub use container_registry::ContainerRegistry;
mod entity_registry;
pub use entity_registry::EntityRegistry;
pub mod explosion;
pub mod gamerules;
mod lighting;
pub(crate) mod rule_ticks;
pub mod time;

use crate::{
    PLUGIN_MANAGER,
    block::{self, registry::BlockRegistry},
    command::client_suggestions,
    entity::{Entity, EntityBase, EntityId, player::Player},
    error::PumpkinError,
    plugin::{
        block::block_break::BlockBreakEvent,
        player::{player_join::PlayerJoinEvent, player_leave::PlayerLeaveEvent},
        world::{chunk_load::ChunkLoad, chunk_save::ChunkSave, chunk_send::ChunkSend},
    },
    server::Server,
};
use bitflags::bitflags;
use border::Worldborder;
use bytes::Bytes;
use explosion::Explosion;
use pumpkin_config::BasicConfiguration;
use pumpkin_data::{
    block::Block,
    entity::{EntityStatus, EntityType},
    particle::Particle,
    sound::{Sound, SoundCategory},
    world::WorldEvent,
};
use pumpkin_macros::send_cancellable;
use pumpkin_protocol::{
    ClientPacket, IdOr, SoundEvent,
    client::play::{
        CEntityStatus, CGameEvent, CLogin, CMultiBlockUpdate, CPlayerInfoUpdate, CRemoveEntities,
        CRemovePlayerInfo, CSoundEffect, CSpawnEntity, GameEvent, PlayerAction,
    },
};
use pumpkin_protocol::{client::play::CLevelEvent, codec::identifier::Identifier};
use pumpkin_protocol::{
    client::play::{
        CBlockUpdate, CDisguisedChatMessage, CExplosion, CRespawn, CSetBlockDestroyStage,
        CWorldEvent,
    },
    codec::var_int::VarInt,
};
use pumpkin_registry::DimensionType;
use pumpkin_util::math::{position::BlockPos, vector3::Vector3};
use pumpkin_util::math::{position::chunk_section_from_pos, vector2::Vector2};
use pumpkin_util::text::{TextComponent, color::NamedColor};
use pumpkin_world::{GENERATION_SETTINGS, GeneratorSetting, biome, level::SyncChunk};
use pumpkin_world::{block::BlockDirection, chunk::ChunkData};
use pumpkin_world::{
    block::registry::{
        get_block_and_state_by_state_id, get_block_by_state_id, get_state_by_state_id,
    },
    coordinates::ChunkRelativeBlockCoordinates,
};
use pumpkin_world::{chunk::TickPriority, level::Level};
use rand::{Rng, thread_rng};
use scoreboard::Scoreboard;
use thiserror::Error;
use time::LevelTime;
use tokio::sync::{RwLock, mpsc};
use tokio::{
    select,
    sync::{Mutex, mpsc::UnboundedReceiver},
};

pub mod beacons;
pub mod border;
pub mod bossbar;
pub mod custom_bossbar;
mod portals;
pub mod scoreboard;
mod storm;
mod structures;
pub mod weather;

use weather::Weather;

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct BlockFlags: u32 {
        const NOTIFY_NEIGHBORS                      = 0b000_0000_0001;
        const NOTIFY_LISTENERS                      = 0b000_0000_0010;
        const NOTIFY_ALL                            = 0b000_0000_0011;
        const FORCE_STATE                           = 0b000_0000_0100;
        const SKIP_DROPS                            = 0b000_0000_1000;
        const MOVED                                 = 0b000_0001_0000;
        const SKIP_REDSTONE_WIRE_STATE_REPLACEMENT  = 0b000_0010_0000;
        const SKIP_BLOCK_ENTITY_REPLACED_CALLBACK   = 0b000_0100_0000;
        const SKIP_BLOCK_ADDED_CALLBACK             = 0b000_1000_0000;
    }
}

#[derive(Debug, Error)]
pub enum GetBlockError {
    ChunkUnavailable,
    InvalidBlockId,
    BlockOutOfWorldBounds,
}

impl std::fmt::Display for GetBlockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl PumpkinError for GetBlockError {
    fn is_kick(&self) -> bool {
        false
    }

    fn severity(&self) -> log::Level {
        log::Level::Warn
    }

    fn client_kick_reason(&self) -> Option<String> {
        None
    }
}

/// Represents a Minecraft world, containing entities, players, and the underlying level data.
///
/// Each dimension (Overworld, Nether, End) typically has its own `World`.
///
/// **Key Responsibilities:**
///
/// - Manages the `Level` instance for handling chunk-related operations.
/// - Stores and tracks active `Player` entities within the world.
/// - Provides a central hub for interacting with the world's entities and environment.
pub struct World {
    structure_queue: std::sync::Mutex<structures::Queue>,
    pub spawners: Mutex<crate::block::spawner::Spawners>,
    pub maps: Arc<Mutex<Vec<crate::entity::maps::Chart>>>,
    pub(crate) devices: crate::block::interactive::Devices,
    pub signs: Mutex<crate::block::fixtures::Signs>,
    pub(crate) container_id: Arc<std::sync::atomic::AtomicU32>,
    pub(crate) open_containers: Arc<RwLock<ContainerRegistry>>,
    /// The underlying level, responsible for chunk management and terrain generation.
    pub level: Arc<Level>,
    /// A map of active players within the world, keyed by their unique UUID.
    pub players: Arc<RwLock<HashMap<uuid::Uuid, Arc<Player>>>>,
    /// A map of active entities within the world, keyed by their unique UUID.
    /// This does not include players.
    pub entities: Arc<RwLock<EntityRegistry>>,
    pub(crate) dormant_carts: std::sync::OnceLock<Vec<crate::entity::persistence::Saved>>,
    pub(crate) hopper_minecart_count: std::sync::atomic::AtomicUsize,
    pub(crate) crystal_placements: std::sync::Mutex<std::collections::HashSet<BlockPos>>,
    /// The world's scoreboard, used for tracking scores, objectives, and display information.
    pub scoreboard: Mutex<Scoreboard>,
    /// Optional TAB list header and footer for players in this world.
    pub tab_list: RwLock<Option<(TextComponent, TextComponent)>>,
    /// World difficulty (`0..=3`) and lock state.
    pub difficulty: std::sync::atomic::AtomicU8,
    pub(crate) custom_spawn: crossbeam::atomic::AtomicCell<Option<(BlockPos, f32)>>,
    pub difficulty_locked: std::sync::atomic::AtomicBool,
    /// Per-world game rules persisted to `pumpkin-gamerules-v1.json`.
    rule_state: rule_ticks::RuleState,
    pub gamerules: Arc<std::sync::RwLock<gamerules::GameRules>>,
    /// Analog output strength (`0..=15`) cached per redstone comparator position.
    pub comparator_outputs: std::sync::RwLock<HashMap<BlockPos, u8>>,
    /// Active configured beacons persisted to `pumpkin-beacons-v1.json`.
    pub beacons: std::sync::RwLock<beacons::BeaconStore>,
    /// Villager trade progression and restock state.
    pub villager_trades: Mutex<crate::entity::mob::villager::VillagerManager>,
    /// Runtime admin block NBT, command minecarts and custom chunk biomes.
    pub admin: RwLock<crate::net::world_admin::WorldAdminState>,
    /// The world's worldborder, defining the playable area and controlling its expansion or contraction.
    pub worldborder: Mutex<Worldborder>,
    /// The world's time, including counting ticks for weather, time cycles, and statistics.
    pub level_time: Mutex<LevelTime>,
    /// The type of dimension the world is in.
    pub dimension_type: DimensionType,
    pub sea_level: i32,
    /// The world's weather, including rain and thunder levels.
    pub weather: Mutex<Weather>,
    pub(crate) records: Mutex<HashMap<BlockPos, i64>>,
    /// Block Behaviour
    pub block_registry: Arc<BlockRegistry>,
    /// A map of unsent block changes, keyed by block position.
    unsent_block_changes: Mutex<HashMap<BlockPos, u16>>,
    /// Chunks whose lighting changed during the current tick and need a single batched `CLightUpdate`.
    unsent_light_chunks: Mutex<std::collections::HashSet<Vector2<i32>>>,
    /// Cached serialized `CChunkData` packet payloads keyed by chunk coordinates.
    packet_epoch: std::sync::atomic::AtomicU64,
    chunk_packet_cache: std::sync::RwLock<HashMap<Vector2<i32>, (u16, Bytes)>>,
    light_masks: std::sync::Mutex<HashMap<Vector2<i32>, u16>>,
    pub(crate) tracker_scratch: std::sync::Mutex<crate::entity::tracker::TrackerScratch>,
    activation_scratch: std::sync::Mutex<crate::entity::tracker::ActivationPlayers>,
    // TODO: entities
}

struct BlockChange {
    position: BlockPos,
    old: u16,
    new: u16,
    released: Option<crate::block::interactive::Contents>,
    paired: Option<BlockPos>,
}

enum Placement {
    Contents(crate::block::interactive::Contents),
    AquaticMob(Arc<dyn EntityBase>),
}

impl World {
    #[must_use]
    pub fn load(
        level: Level,
        dimension_type: DimensionType,
        block_registry: Arc<BlockRegistry>,
    ) -> Self {
        // TODO
        let generation_settings = GENERATION_SETTINGS
            .get(&GeneratorSetting::Overworld)
            .unwrap();
        let border = Worldborder::from_level(&level.level_info);
        let world_path = level.root().to_owned();
        let scoreboard = Scoreboard::load(&world_path).unwrap_or_else(|err| {
            log::error!("Cannot load scoreboard state, refusing overwrites until restart: {err}");
            Scoreboard::failed()
        });
        let admin =
            crate::net::world_admin::WorldAdminState::load(&world_path).unwrap_or_else(|err| {
                log::error!(
                    "Cannot load world admin state, refusing overwrites until restart: {err}"
                );
                crate::net::world_admin::WorldAdminState::failed()
            });
        let rules = gamerules::GameRules::load(&world_path).unwrap_or_else(|err| {
            log::error!("Cannot load gamerules, refusing overwrites until restart: {err}");
            gamerules::GameRules::failed()
        });
        let beacons = beacons::BeaconStore::load(&world_path).unwrap_or_else(|err| {
            log::error!("Cannot load beacons, refusing overwrites until restart: {err}");
            beacons::BeaconStore::failed()
        });
        let villager_trades = crate::entity::mob::villager::VillagerManager::load(&world_path)
            .unwrap_or_else(|err| {
                log::error!(
                    "Villager trading disabled until restart. Cannot load villager state: {err}"
                );
                crate::entity::mob::villager::VillagerManager::unavailable()
            });
        let saved_difficulty = u8::try_from(level.level_info.difficulty)
            .ok()
            .filter(|&d| d <= 3)
            .unwrap_or(pumpkin_config::BASIC_CONFIG.default_difficulty.clone() as u8);
        let info = &level.level_info;
        let custom_spawn = info.pumpkin_custom_spawn.then_some((
            BlockPos::new(info.spawn_x, info.spawn_y, info.spawn_z),
            info.spawn_angle,
        ));
        let day_time = info.day_time;
        let saved_difficulty_locked = level.level_info.difficulty_locked;
        Self {
            level: Arc::new(level),
            maps: Arc::new(Mutex::new(
                crate::entity::maps::load(&world_path).expect("Cannot restore maps safely"),
            )),
            spawners: Mutex::new(
                crate::block::spawner::load(&world_path).expect("Cannot load spawners safely"),
            ),
            devices: crate::block::interactive::Devices::load(&world_path),
            signs: Default::default(),
            structure_queue: Default::default(),
            container_id: Default::default(),
            open_containers: Default::default(),
            players: Arc::new(RwLock::new(HashMap::new())),
            entities: Arc::new(RwLock::new(EntityRegistry::default())),
            dormant_carts: std::sync::OnceLock::new(),
            hopper_minecart_count: std::sync::atomic::AtomicUsize::new(0),
            crystal_placements: Default::default(),
            scoreboard: Mutex::new(scoreboard),
            tab_list: RwLock::new(None),
            difficulty: std::sync::atomic::AtomicU8::new(saved_difficulty),
            custom_spawn: crossbeam::atomic::AtomicCell::new(custom_spawn),
            difficulty_locked: std::sync::atomic::AtomicBool::new(saved_difficulty_locked),
            rule_state: Default::default(),
            gamerules: Arc::new(std::sync::RwLock::new(rules)),
            comparator_outputs: std::sync::RwLock::new(HashMap::new()),
            beacons: std::sync::RwLock::new(beacons),
            villager_trades: Mutex::new(villager_trades),
            admin: RwLock::new(admin),
            worldborder: Mutex::new(border),
            level_time: Mutex::new(LevelTime {
                time_of_day: day_time,
                ..LevelTime::new()
            }),
            dimension_type,
            weather: Mutex::new(Weather::new()),
            records: Default::default(),
            block_registry,
            sea_level: match dimension_type {
                DimensionType::TheNether => 32,
                DimensionType::TheEnd => 0,
                _ => generation_settings.sea_level,
            },
            unsent_block_changes: Mutex::new(HashMap::new()),
            unsent_light_chunks: Mutex::new(std::collections::HashSet::new()),
            packet_epoch: Default::default(),
            chunk_packet_cache: std::sync::RwLock::new(HashMap::new()),
            light_masks: Default::default(),
            tracker_scratch: Default::default(),
            activation_scratch: Default::default(),
        }
    }

    pub fn invalidate_chunk_cache(&self, pos: Vector2<i32>) {
        self.invalidate_chunk_caches_iter(std::iter::once(pos));
    }

    pub(crate) fn chunk_packet_cache_len(&self) -> usize {
        self.chunk_packet_cache
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .len()
    }

    pub fn get_comparator_output(&self, pos: &BlockPos) -> u8 {
        self.comparator_outputs
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(pos)
            .copied()
            .unwrap_or(0)
    }

    pub fn set_comparator_output(&self, pos: BlockPos, value: u8) {
        let mut map = self
            .comparator_outputs
            .write()
            .unwrap_or_else(|e| e.into_inner());
        if value == 0 {
            map.remove(&pos);
        } else {
            map.insert(pos, value.min(15));
        }
    }

    pub fn remove_comparator_output(&self, pos: &BlockPos) -> u8 {
        self.comparator_outputs
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(pos)
            .unwrap_or(0)
    }

    pub async fn update_comparators(self: &Arc<Self>, pos: &BlockPos) {
        for dir in BlockDirection::horizontal() {
            let neighbor = pos.offset(dir.to_offset());
            let Ok((block, state)) = self.get_block_and_block_state(&neighbor).await else {
                continue;
            };
            if block == Block::COMPARATOR {
                self.block_registry
                    .on_neighbor_update(self, &block, &neighbor, &Block::COMPARATOR, false)
                    .await;
            } else if state.is_solid {
                let far = neighbor.offset(dir.to_offset());
                if let Ok(far_block) = self.get_block(&far).await
                    && far_block == Block::COMPARATOR
                {
                    self.block_registry
                        .on_neighbor_update(self, &far_block, &far, &Block::COMPARATOR, false)
                        .await;
                }
            }
        }
    }

    pub fn invalidate_chunk_caches(&self, chunks: &[Vector2<i32>]) {
        if chunks.is_empty() {
            return;
        }
        self.invalidate_chunk_caches_iter(chunks.iter().copied());
    }

    pub(crate) fn invalidate_chunk_caches_iter(
        &self,
        chunks: impl IntoIterator<Item = Vector2<i32>>,
    ) {
        let mut iter = chunks.into_iter();
        let Some(first) = iter.next() else {
            return;
        };
        let mut cache = self
            .chunk_packet_cache
            .write()
            .unwrap_or_else(|e| e.into_inner());
        self.packet_epoch.fetch_add(1, Ordering::Release);
        // Light crosses the chunk boundary even when the neighbor mask stays unchanged.
        for pos in std::iter::once(first).chain(iter) {
            for x in -1..=1 {
                for z in -1..=1 {
                    cache.remove(&Vector2::new(pos.x + x, pos.z + z));
                }
            }
        }
    }

    pub async fn get_or_build_chunk_packet(
        &self,
        pos: Vector2<i32>,
        chunk: &SyncChunk,
    ) -> Option<Bytes> {
        let epoch = self.packet_epoch.load(Ordering::Acquire);
        let neighborhood = self.light_neighborhood(pos, chunk);
        let mask = neighborhood.mask();
        if let Some((_, cached)) = self
            .chunk_packet_cache
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&pos)
            .filter(|(saved, _)| *saved == mask)
            .cloned()
        {
            return Some(cached);
        }
        let (biomes, admin_entries) = {
            let admin = self.admin.read().await;
            let biomes = admin.chunk_biomes.get(&pos).copied();
            let entries = if admin.blocks.is_empty() {
                Vec::new()
            } else {
                let min_x = pos.x << 4;
                let max_x = min_x + 15;
                let min_z = pos.z << 4;
                let max_z = min_z + 15;
                admin
                    .blocks
                    .iter()
                    .filter(|(p, _)| {
                        p.0.x >= min_x && p.0.x <= max_x && p.0.z >= min_z && p.0.z <= max_z
                    })
                    .map(|(p, data)| (*p, data.clone()))
                    .collect()
            };
            (biomes, entries)
        };
        // Keep the sorted read guards through cache publication. A writer
        // must invalidate after this insert, never just before it.
        let guards = neighborhood.read().await;
        let packet_bytes: Bytes = {
            let (center, neighbors) = guards.parts();
            let biomes = biomes.map(|ids| ids.to_vec()).or_else(|| {
                let ids = |names: &[String]| {
                    names
                        .iter()
                        .map(|v| {
                            pumpkin_registry::SYNCED_REGISTRIES
                                .biome_id(v)
                                .unwrap_or(10)
                        })
                        .collect::<Vec<_>>()
                };
                let g = &center.generation;
                if g.cells.len() == 64 * pumpkin_world::chunk::SUBCHUNKS_COUNT {
                    let palette = ids(&g.palette);
                    return Some(
                        g.cells
                            .iter()
                            .map(|&v| palette.get(v as usize).copied().unwrap_or(10))
                            .collect(),
                    );
                }
                (center.generated_biomes.len() == pumpkin_world::chunk::SUBCHUNKS_COUNT)
                    .then(|| ids(&center.generated_biomes))
            });
            let block_entities = self.chunk_block_entities(pos, center, &admin_entries);
            let mut packet = pumpkin_protocol::client::play::CChunkData::with_extras_and_neighbors(
                center,
                biomes.as_deref(),
                &block_entities,
                neighbors,
            );
            packet.compact_dimension = self.compact_dimension();
            packet.biome_bits = pumpkin_registry::SYNCED_REGISTRIES.biome_bits();
            let mut buf = Vec::with_capacity(8192);
            if let Err(err) = packet.write(&mut buf) {
                log::error!("Failed to serialize chunk ({}, {}): {}", pos.x, pos.z, err);
                return None;
            }
            buf.into()
        };
        let mut cache = self
            .chunk_packet_cache
            .write()
            .unwrap_or_else(|e| e.into_inner());
        let max_entries = pumpkin_config::advanced_config()
            .limits
            .chunk_packet_cache_max_entries;
        if cache.len() >= max_entries {
            cache.clear();
        }
        if max_entries != 0 && epoch == self.packet_epoch.load(Ordering::Acquire) {
            cache.insert(pos, (mask, packet_bytes.clone()));
        }
        Some(packet_bytes)
    }

    #[must_use]
    pub fn current_difficulty(&self) -> pumpkin_util::Difficulty {
        match self.difficulty.load(Ordering::Relaxed) {
            0 => pumpkin_util::Difficulty::Peaceful,
            1 => pumpkin_util::Difficulty::Easy,
            3 => pumpkin_util::Difficulty::Hard,
            _ => pumpkin_util::Difficulty::Normal,
        }
    }

    pub async fn save_world(&self, shutdown: bool) -> bool {
        let mut complete = true;
        if let Err(err) = self.save_spawners().await {
            complete = false;
            log::error!("Cannot save spawners: {err}");
        }
        if let Err(err) = self.save_maps().await {
            complete = false;
            log::error!("Cannot save maps: {err}");
        }
        if let Err(err) = self.save_mobs().await {
            complete = false;
            log::error!("Cannot save animals and vehicles: {err}");
        }
        if let Err(e) = self.save_signs().await {
            complete = false;
            log::error!("Cannot save signs: {e}");
        }
        let world_path = self.level.root().to_owned();
        if let Err(err) = self.villager_trades.lock().await.flush_gossip() {
            complete = false;
            log::error!("Cannot save villager reputation: {err}");
        }
        if let Err(err) = self.devices.save(&world_path) {
            complete = false;
            log::error!("Cannot save interactive blocks: {err}");
        }
        if let Err(err) = self.scoreboard.lock().await.save(&world_path) {
            complete = false;
            log::error!("Cannot save scoreboard state: {err}");
        }
        let admin_encoded = self.admin.read().await.encode_for_save();
        if let Err(err) = admin_encoded.and_then(|bytes| {
            crate::net::world_admin::WorldAdminState::write_saved(&world_path, bytes.as_deref())
        }) {
            complete = false;
            log::error!("Cannot save world admin state: {err}");
        }
        let gamerules = self
            .gamerules
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Err(err) = gamerules.save(&world_path) {
            complete = false;
            log::error!("Cannot save gamerules: {err}");
        }
        if let Err(err) = self
            .beacons
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .save(&world_path)
        {
            complete = false;
            log::error!("Cannot save beacons: {err}");
        }
        let mut info = self.level.level_info.clone();
        info.day_time = self.level_time.lock().await.time_of_day;
        if let Some((pos, yaw)) = self.custom_spawn.load() {
            info.spawn_x = pos.0.x;
            info.spawn_y = pos.0.y;
            info.spawn_z = pos.0.z;
            info.spawn_angle = yaw;
            info.pumpkin_custom_spawn = true;
        }
        info.difficulty = self.difficulty.load(Ordering::Relaxed) as i8;
        info.difficulty_locked = self.difficulty_locked.load(Ordering::Relaxed);
        self.worldborder.lock().await.save(&mut info);
        if shutdown {
            self.level.shutdown_with_info(info).await && complete
        } else if complete {
            if let Err(err) = self.level.checkpoint(info).await {
                log::error!("World checkpoint failed: {err}");
                return false;
            }
            true
        } else {
            false
        }
    }

    pub async fn set_tab_list(&self, header: TextComponent, footer: TextComponent) {
        *self.tab_list.write().await = Some((header.clone(), footer.clone()));
        self.broadcast_packet_all(&pumpkin_protocol::client::play::CTabList {
            header: &header,
            footer: &footer,
        })
        .await;
    }

    pub async fn delete_chat_message(&self, signature: &[u8; 256]) {
        let players: Vec<Arc<Player>> = self.players.read().await.values().cloned().collect();
        for player in players {
            player.delete_chat_message(signature).await;
        }
    }

    pub async fn send_entity_status(&self, entity: &Entity, status: EntityStatus) {
        entity
            .tracked(self, &CEntityStatus::new(entity.entity_id, status as i8))
            .await;
    }

    /// Broadcasts a packet to all connected players within the world.
    ///
    /// Sends the specified packet to every player currently logged in to the world.
    ///
    /// **Note:** This function acquires a lock on the `current_players` map, ensuring thread safety.
    pub async fn broadcast_packet_all<P>(&self, packet: &P)
    where
        P: ClientPacket,
    {
        self.broadcast_packet_except(&[], packet).await;
    }

    pub async fn broadcast_message(
        &self,
        message: &TextComponent,
        sender_name: &TextComponent,
        chat_type: u32,
        target_name: Option<&TextComponent>,
    ) {
        self.broadcast_packet_all(&CDisguisedChatMessage::new(
            message,
            (chat_type + 1).into(),
            sender_name,
            target_name,
        ))
        .await;
    }

    /// Broadcasts a packet to all connected players within the world, excluding the specified players.
    ///
    /// Sends the specified packet to every player currently logged in to the world, excluding the players listed in the `except` parameter.
    ///
    /// **Note:** This function acquires a lock on the `current_players` map, ensuring thread safety.
    pub async fn broadcast_packet_except<P>(&self, except: &[uuid::Uuid], packet: &P)
    where
        P: ClientPacket,
    {
        let mut inline: [Option<Arc<Player>>; 4] = [None, None, None, None];
        let mut inline_len = 0usize;
        let mut overflow: Vec<Arc<Player>> = Vec::new();
        {
            let current_players = self.players.read().await;
            for (uuid, player) in current_players.iter() {
                if !except.contains(uuid) {
                    if inline_len < inline.len() {
                        inline[inline_len] = Some(player.clone());
                        inline_len += 1;
                    } else {
                        overflow.push(player.clone());
                    }
                }
            }
        }
        if inline_len == 0 {
            return;
        }
        let mut packet_buf = Vec::with_capacity(64);
        if let Err(err) = packet.write(&mut packet_buf) {
            log::error!("Failed to serialize packet {}: {}", P::PACKET_ID, err);
            return;
        }
        let packet_data: Bytes = packet_buf.into();
        if inline_len == 1 {
            inline[0]
                .take()
                .unwrap()
                .client
                .enqueue_packet_data(packet_data)
                .await;
            return;
        }
        for player in inline.into_iter().take(inline_len).flatten() {
            player.client.enqueue_packet_data(packet_data.clone()).await;
        }
        for player in overflow {
            player.client.enqueue_packet_data(packet_data.clone()).await;
        }
    }

    pub async fn spawn_particle(
        &self,
        position: Vector3<f64>,
        offset: Vector3<f32>,
        max_speed: f32,
        particle_count: i32,
        pariticle: Particle,
    ) {
        self.broadcast_packet_all(&pumpkin_protocol::client::play::CParticle::new(
            false,
            false,
            position,
            offset,
            max_speed,
            particle_count,
            VarInt(pariticle as i32),
            &[],
        ))
        .await;
    }

    pub async fn play_sound(&self, sound: Sound, category: SoundCategory, position: &Vector3<f64>) {
        self.play_sound_raw(sound as u16, category, position, 1.0, 1.0)
            .await;
    }

    pub async fn play_sound_raw(
        &self,
        sound_id: u16,
        category: SoundCategory,
        position: &Vector3<f64>,
        volume: f32,
        pitch: f32,
    ) {
        let seed = thread_rng().r#gen::<f64>();
        let packet = CSoundEffect::new(
            IdOr::Id(u32::from(sound_id)),
            category,
            position,
            volume,
            pitch,
            seed,
        );
        self.broadcast_packet_all(&packet).await;
    }

    pub async fn play_block_sound(
        &self,
        sound: Sound,
        category: SoundCategory,
        position: BlockPos,
    ) {
        let new_vec = Vector3::new(
            f64::from(position.0.x) + 0.5,
            f64::from(position.0.y) + 0.5,
            f64::from(position.0.z) + 0.5,
        );
        self.play_sound(sound, category, &new_vec).await;
    }

    pub async fn play_record(&self, record_id: i32, position: BlockPos) {
        if let Some((_, song)) = pumpkin_registry::SYNCED_REGISTRIES
            .jukebox_song
            .get_index(record_id as usize)
        {
            let until =
                self.level_time.lock().await.world_age + (song.length_in_seconds * 20.) as i64;
            self.records.lock().await.insert(position, until);
        }
        self.broadcast_packet_all(&CLevelEvent::new(
            WorldEvent::JukeboxStartsPlaying as i32,
            position,
            record_id,
            false,
        ))
        .await;
    }

    pub async fn stop_record(&self, position: BlockPos) {
        self.records.lock().await.remove(&position);
        self.broadcast_packet_all(&CLevelEvent::new(
            WorldEvent::JukeboxStopsPlaying as i32,
            position,
            0,
            false,
        ))
        .await;
    }

    pub async fn tick(self: &Arc<Self>, server: &Server) {
        use crate::server::timings::TimingsPhase;
        use std::time::Instant;

        let t0 = Instant::now();
        self.flush_block_updates().await;
        server
            .timings
            .record_phase(TimingsPhase::FlushBlocksAndLight, t0.elapsed());

        // world ticks
        self.tick_structures().await;
        let t_world = Instant::now();
        {
            let advance_daylight = self
                .gamerules
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .do_daylight_cycle;
            let mut level_time = self.level_time.lock().await;
            level_time.tick_time_with_cycle(advance_daylight);
            if level_time.world_age % 20 == 0 {
                level_time.send_time(self).await;
            }
        }

        {
            if matches!(self.dimension_type, DimensionType::Overworld) {
                let mut weather = self.weather.lock().await;
                weather.tick_weather(self).await;
            }
        };
        let mut world_ns = t_world.elapsed();

        let t_sched = Instant::now();
        self.tick_scheduled_block_ticks().await;
        server
            .timings
            .record_phase(TimingsPhase::ScheduledTicks, t_sched.elapsed());

        let t_rand = Instant::now();
        self.tick_random_blocks().await;
        server
            .timings
            .record_phase(TimingsPhase::RandomTicks, t_rand.elapsed());

        let t_sleep = Instant::now();
        self.tick_sleep().await;
        world_ns += t_sleep.elapsed();

        let tick = self.level_time.lock().await.world_age;
        let cfg = pumpkin_config::advanced_config();
        let rate = cfg.performance.mob_spawner_tick_rate;
        if rate > 0 && tick % i64::from(rate) == 0 {
            let t_spw = Instant::now();
            self.tick_spawners().await;
            server
                .timings
                .record_phase(TimingsPhase::Spawners, t_spw.elapsed());
        }
        let gc = cfg.chunk_gc.period_in_ticks;
        if gc > 0 && tick % i64::from(gc) == 0 {
            let t_gc = Instant::now();
            let stale: Vec<_> = self
                .level
                .loaded_chunks
                .iter()
                .map(|e| *e.key())
                .filter(|k| !self.level.is_chunk_watched(k))
                .take(cfg.performance.chunk_tasks_per_tick as usize)
                .collect();
            if !stale.is_empty() {
                self.level.clean_chunks(&stale).await;
                self.invalidate_chunk_caches(&stale);
            }
            server
                .timings
                .record_phase(TimingsPhase::ChunkGc, t_gc.elapsed());
        }
        let limit = pumpkin_config::advanced_config()
            .hopper
            .budget(tick, pumpkin_config::BASIC_CONFIG.tps);
        if limit > 0 {
            let t_hop = Instant::now();
            self.tick_hoppers(limit).await;
            server
                .timings
                .record_phase(TimingsPhase::Hoppers, t_hop.elapsed());
        }

        let t_fur = Instant::now();
        self.tick_furnaces().await;
        server
            .timings
            .record_phase(TimingsPhase::Furnaces, t_fur.elapsed());

        let t_dev = Instant::now();
        self.tick_devices().await;
        self.tick_brewing(server).await;
        server
            .timings
            .record_phase(TimingsPhase::DevicesAndBrewing, t_dev.elapsed());

        // Avoid holding the player map across effect and fishing broadcasts.
        let ticking_players: Vec<_> = self.players.read().await.values().cloned().collect();
        let t_env = Instant::now();
        if tick % 200 == 0 {
            self.records.lock().await.retain(|_, until| *until > tick);
        }
        self.tick_storm(&ticking_players).await;
        Box::pin(self.tick_rule_events(server, tick, &ticking_players)).await;
        let phys = &pumpkin_config::advanced_config().world_physics;
        if phys.beacon_aoe_enabled && tick % i64::from(phys.beacon_pulse_interval_ticks) == 0 {
            self.tick_beacons(&ticking_players).await;
        }
        if tick % 40 == 0 {
            self.tick_villages(&ticking_players).await;
        }
        world_ns += t_env.elapsed();
        server
            .timings
            .record_phase(TimingsPhase::WeatherAndWorld, world_ns);

        let t_players = Instant::now();
        for player in &ticking_players {
            player.follow_camera().await;
            player.tick(server).await;
            self.portal_tick(player, server).await;
        }
        server
            .timings
            .record_phase(TimingsPhase::Players, t_players.elapsed());

        let active_players: Vec<_> = self.players.read().await.values().cloned().collect();
        let entities_to_tick: Vec<_> = self.entities.read().await.values().cloned().collect();
        self.tick_cramming(tick, &active_players, &entities_to_tick)
            .await;
        let tracking_interval = i64::from(
            pumpkin_config::advanced_config()
                .entity_tracking_range
                .update_interval_ticks,
        )
        .max(1);
        if tick % tracking_interval == 0 {
            let t_trk = Instant::now();
            self.refresh_viewers(&entities_to_tick, &active_players)
                .await;
            server
                .timings
                .record_phase(TimingsPhase::EntityTracking, t_trk.elapsed());
        }

        // Batch grounded contact positions by chunk so each chunk is read-locked once per tick.
        let t_plates = Instant::now();
        let mut contacts = Vec::with_capacity(active_players.len() * 4 + entities_to_tick.len());
        let mut player_positions = Vec::with_capacity(active_players.len());
        for player in &active_players {
            let p = player.position();
            player_positions.push(p);
            for x in [-0.23, 0.23] {
                for z in [-0.23, 0.23] {
                    let pos = BlockPos::floored(p.x + x, p.y, p.z + z);
                    if (-64..320).contains(&pos.0.y) {
                        contacts.push((pos.chunk_and_chunk_relative_position().0, pos));
                    }
                }
            }
        }
        for e in &entities_to_tick {
            let entity = e.get_entity();
            if entity.on_ground.load(std::sync::atomic::Ordering::Relaxed) {
                let pos = entity.block_pos.load();
                if (-64..320).contains(&pos.0.y) {
                    contacts.push((pos.chunk_and_chunk_relative_position().0, pos));
                }
            }
        }
        let mut plate_hits = Vec::new();
        if !contacts.is_empty() {
            contacts.sort_unstable_by_key(|(c, p)| (c.x, c.z, p.0.x, p.0.y, p.0.z));
            contacts.dedup();
            let mut i = 0;
            while i < contacts.len() {
                let chunk_pos = contacts[i].0;
                let mut end = i + 1;
                while end < contacts.len() && contacts[end].0 == chunk_pos {
                    end += 1;
                }
                if let Some(chunk) = self
                    .level
                    .try_get_chunk(chunk_pos)
                    .map(|c| c.value().clone())
                {
                    let guard = chunk.read().await;
                    for &(_, pos) in &contacts[i..end] {
                        let rel = pos.chunk_and_chunk_relative_position().1;
                        if let Some(id) = guard
                            .blocks
                            .get_block(ChunkRelativeBlockCoordinates::from(rel))
                            && crate::block::blocks::redstone::plates::is_unpowered_plate(id)
                        {
                            plate_hits.push((pos, id));
                        }
                    }
                }
                i = end;
            }
        }
        for (pos, id) in plate_hits {
            crate::block::blocks::redstone::plates::touch_state(self, pos, id).await;
        }
        server
            .timings
            .record_phase(TimingsPhase::PressurePlates, t_plates.elapsed());

        // Entity ticks
        if tick % 200 == 0 && !active_players.is_empty() {
            // Advance per-chunk InhabitedTime for player-occupied watched chunks using read locks only.
            let mut visited: Vec<Vector2<i32>> = Vec::with_capacity(active_players.len());
            for p in &active_players {
                let cpos = p.living_entity.entity.chunk_pos.load();
                if !visited.contains(&cpos) {
                    visited.push(cpos);
                }
            }
            let mark_dirty = tick % 6000 == 0;
            for cpos in visited {
                if let Some(chunk) = self.level.try_get_chunk(cpos).map(|c| c.value().clone()) {
                    if mark_dirty {
                        if let Ok(mut guard) = chunk.try_write() {
                            guard
                                .inhabited_time
                                .fetch_add(200, std::sync::atomic::Ordering::Relaxed);
                            guard.dirty = true;
                        } else {
                            chunk
                                .read()
                                .await
                                .inhabited_time
                                .fetch_add(200, std::sync::atomic::Ordering::Relaxed);
                        }
                    } else {
                        chunk
                            .read()
                            .await
                            .inhabited_time
                            .fetch_add(200, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            }
        }
        let t_spawn = Instant::now();
        self.natural_spawns(tick, &active_players, &entities_to_tick)
            .await;
        server
            .timings
            .record_phase(TimingsPhase::NaturalSpawns, t_spawn.elapsed());

        let t_ent = Instant::now();
        let activation_guard = crate::entity::tracker::ActivationGuard::take(
            &self.activation_scratch,
            &player_positions,
        );
        let player_positions = activation_guard.players();
        let detailed = server.timings.detailed_enabled();
        let mut entity_batch: HashMap<&'static str, (u64, u64, u64)> = HashMap::new();
        for entity in entities_to_tick {
            if !crate::entity::tracker::active(entity.as_ref(), tick, player_positions) {
                continue;
            }
            let e_start = detailed.then(Instant::now);
            entity.tick(server).await;
            if !active_players.is_empty()
                && (entity.dropped_item().is_some() || entity.exp_orb().is_some())
            {
                let entity_box = entity.get_entity().bounding_box.load();
                let mut collided_player = None;
                for player in &active_players {
                    if player.gamemode.load() == pumpkin_util::GameMode::Spectator
                        || player.living_entity.health.load() <= 0.0
                    {
                        continue;
                    }
                    if player
                        .living_entity
                        .entity
                        .bounding_box
                        .load()
                        .expand(1.0, 0.5, 1.0)
                        .intersects(&entity_box)
                    {
                        collided_player = Some(player.clone());
                        break;
                    }
                }
                if let Some(player) = collided_player {
                    entity.on_player_collision(player).await;
                }
            }
            if let Some(start) = e_start {
                let ns = start.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64;
                let entry = entity_batch
                    .entry(entity.get_entity().entity_type.resource_name)
                    .or_insert((0, 0, 0));
                entry.0 = entry.0.saturating_add(ns);
                entry.1 = entry.1.max(ns);
                entry.2 += 1;
            }
        }
        if detailed && !entity_batch.is_empty() {
            server.timings.record_entity_batch(entity_batch);
        }
        server
            .timings
            .record_phase(TimingsPhase::Entities, t_ent.elapsed());
    }

    pub async fn flush_block_updates(&self) {
        let mut block_state_updates_by_chunk_section: HashMap<_, Vec<_>> = HashMap::new();
        {
            let mut unsent = self.unsent_block_changes.lock().await;
            if !unsent.is_empty() {
                for (position, block_state_id) in unsent.drain() {
                    let chunk_section = chunk_section_from_pos(&position);
                    block_state_updates_by_chunk_section
                        .entry(chunk_section)
                        .or_default()
                        .push((position, block_state_id));
                }
            }
        }

        self.refresh_light_borders().await;
        let dirty_light_chunks: Vec<Vector2<i32>> = {
            let mut unsent = self.unsent_light_chunks.lock().await;
            if unsent.is_empty() {
                Vec::new()
            } else {
                unsent.drain().collect()
            }
        };

        if block_state_updates_by_chunk_section.is_empty() && dirty_light_chunks.is_empty() {
            return;
        }

        let players: Vec<Arc<Player>> = self.players.read().await.values().cloned().collect();
        if players.is_empty() {
            return;
        }

        for (chunk_section, updates) in block_state_updates_by_chunk_section {
            if updates.is_empty() {
                continue;
            }
            let mut inline: [Option<&Arc<Player>>; 4] = [None; 4];
            let mut inline_len = 0usize;
            let mut overflow: Vec<&Arc<Player>> = Vec::new();
            for player in &players {
                if player
                    .watched_section
                    .load()
                    .is_within_distance(chunk_section.x, chunk_section.z)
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
                continue;
            }
            let mut packet_buf = Vec::with_capacity(if updates.len() == 1 {
                16
            } else {
                16 + updates.len() * 6
            });
            let serialized = if updates.len() == 1 {
                let (block_pos, block_state_id) = updates[0];
                CBlockUpdate::new(block_pos, i32::from(block_state_id).into())
                    .write(&mut packet_buf)
            } else {
                CMultiBlockUpdate::new(updates).write(&mut packet_buf)
            };
            if let Err(err) = serialized {
                log::error!("Failed to serialize block update packet: {err}");
                continue;
            }
            let packet_data: Bytes = packet_buf.into();
            if inline_len == 1 {
                inline[0]
                    .unwrap()
                    .client
                    .enqueue_packet_data(packet_data)
                    .await;
                continue;
            }
            for player in inline.into_iter().take(inline_len).flatten() {
                player.client.enqueue_packet_data(packet_data.clone()).await;
            }
            for player in overflow {
                player.client.enqueue_packet_data(packet_data.clone()).await;
            }
        }

        for chunk_pos in dirty_light_chunks {
            self.send_light_update_to(chunk_pos, &players).await;
        }
    }

    pub async fn tick_scheduled_block_ticks(self: &Arc<Self>) {
        let blocks_to_tick = self.level.get_and_tick_block_ticks().await;

        for scheduled_tick in blocks_to_tick {
            let Some(state_id) =
                crate::entity::ai::path::loaded_state(self, scheduled_tick.block_pos).await
            else {
                continue;
            };
            if pumpkin_world::block::registry::get_block_id_by_state_id(state_id)
                != Some(scheduled_tick.target_block_id)
            {
                continue;
            }
            let Some(block) = Block::from_id(scheduled_tick.target_block_id) else {
                continue;
            };
            if let Some(pumpkin_block) = self.block_registry.get_pumpkin_block(&block) {
                pumpkin_block
                    .on_scheduled_tick(self, &block, &scheduled_tick.block_pos)
                    .await;
            }
        }
    }

    pub async fn tick_random_blocks(self: &Arc<Self>) {
        let random_tick_speed = self
            .gamerules
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .random_tick_speed;
        if random_tick_speed <= 0 {
            return;
        }
        let samples = random_tick_speed as usize;
        let watched_chunks: Vec<_> = self
            .level
            .loaded_chunks
            .iter()
            .filter(|e| self.level.is_chunk_watched(e.key()))
            .map(|e| (*e.key(), Arc::clone(e.value())))
            .collect();
        if watched_chunks.is_empty() {
            return;
        }

        let targets = self.block_registry.random_tick_targets();
        let mut to_tick = Vec::new();
        let mut vines = Vec::new();
        let spread = self
            .gamerules
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .do_vines_spread;
        // Fast local xorshift64 seeded once per tick avoids thousands of thread_rng TLS lookups.
        let mut rng_state = rand::random::<u64>() | 1;
        let mut next_block_idx = || -> usize {
            rng_state ^= rng_state << 13;
            rng_state ^= rng_state >> 7;
            rng_state ^= rng_state << 17;
            (rng_state as usize) & 0x0FFF
        };
        for (chunk_pos, chunk) in watched_chunks {
            let chunk_guard = chunk.read().await;
            if let pumpkin_world::chunk::ChunkBlocks::Subchunks(subchunks) = &chunk_guard.blocks {
                for (section_idx, subchunk) in subchunks.iter().enumerate() {
                    if matches!(
                        subchunk,
                        pumpkin_world::chunk::SubchunkBlocks::Homogeneous(0)
                    ) {
                        continue;
                    }
                    let base_y = (section_idx as i32) * 16 - 64;
                    for _ in 0..samples {
                        let idx = next_block_idx();
                        let state_id = match subchunk {
                            pumpkin_world::chunk::SubchunkBlocks::Homogeneous(s) => *s,
                            pumpkin_world::chunk::SubchunkBlocks::Heterogeneous(blocks) => {
                                blocks[idx]
                            }
                        };
                        if state_id == 0 {
                            continue;
                        }
                        if spread && rule_ticks::rand_vine_candidate(state_id) {
                            vines.push((
                                BlockPos::new(
                                    chunk_pos.x * 16 + (idx & 15) as i32,
                                    base_y + ((idx >> 8) & 15) as i32,
                                    chunk_pos.z * 16 + ((idx >> 4) & 15) as i32,
                                ),
                                state_id,
                            ));
                        }
                        if let Some(&Some(target)) = targets.get(usize::from(state_id)) {
                            let x = (idx & 0xF) as i32;
                            let z = ((idx >> 4) & 0xF) as i32;
                            let y = ((idx >> 8) & 0xF) as i32;
                            to_tick.push((
                                BlockPos::new(
                                    chunk_pos.x * 16 + x,
                                    base_y + y,
                                    chunk_pos.z * 16 + z,
                                ),
                                target,
                            ));
                        }
                    }
                }
            }
        }

        for (pos, id) in vines {
            self.spread_vine(pos, id).await;
        }
        for (pos, target) in to_tick {
            if !crate::entity::ai::path::loaded_state(self, pos)
                .await
                .and_then(pumpkin_world::block::registry::get_block_id_by_state_id)
                .is_some_and(|current_id| current_id == target.block_id)
            {
                continue;
            }
            let Some(block) = Block::from_id(target.block_id) else {
                continue;
            };
            if target.handler
                && let Some(pumpkin_block) = self.block_registry.get_pumpkin_block(&block)
            {
                pumpkin_block.random_tick(&block, self, &pos).await;
            }
            if target.extra {
                if matches!(block.name, "beehive" | "bee_nest" | "conduit") {
                    self.discover_device(pos, block.name).await;
                }
                if block.name.contains("copper") {
                    crate::block::structures::oxidize(self, &block, pos).await;
                }
            }
        }
    }

    /// Compass anchor. A temporary safe landing must not move the configured spawn.
    pub async fn world_spawn_position(&self) -> Vector3<f64> {
        if let Some((pos, _)) = self.custom_spawn.load() {
            return pos.to_f64();
        }
        let info = &self.level.level_info;
        let (x, y, z) = (info.spawn_x, info.spawn_y, info.spawn_z);
        let pos = BlockPos::new(x, y, z);
        let default = pumpkin_world::world_info::LevelData::default();
        let implicit = (x, y, z) == (default.spawn_x, default.spawn_y, default.spawn_z);
        let height = if !implicit
            && (-64..319).contains(&y)
            && self
                .get_block_state(&pos)
                .await
                .is_ok_and(|state| state.air)
            && self
                .get_block_state(&pos.up())
                .await
                .is_ok_and(|state| state.air)
        {
            y
        } else {
            self.get_top_block(Vector2::new(x, z)).await + 1
        };
        Vector3::new(f64::from(x), f64::from(height), f64::from(z))
    }

    pub(crate) async fn safe_spawn_at(&self, pos: BlockPos) -> bool {
        if !(-63..319).contains(&pos.0.y) || !self.worldborder.lock().await.contains_block(&pos) {
            return false;
        }
        // Use one chunk snapshot for the floor, feet and head.
        let Ok(chunk) = self.get_chunk(&pos).await else {
            return false;
        };
        let chunk = chunk.read().await;
        Self::supported_landing(&chunk, pos)
    }

    fn supported_landing(chunk: &pumpkin_world::chunk::ChunkData, pos: BlockPos) -> bool {
        let at = |p: BlockPos| {
            let (_, relative) = p.chunk_and_chunk_relative_position();
            chunk
                .blocks
                .get_block(ChunkRelativeBlockCoordinates::from(relative))
                .and_then(get_block_and_state_by_state_id)
        };
        let Some((floor, state)) = at(pos.down()) else {
            return false;
        };
        let shapes = pumpkin_world::block::registry::collision_shapes(state.id).unwrap_or_default();
        // Reject walls extending into the player's feet and shapes with a hollow center.
        state.is_solid
            && shapes.iter().all(|shape| shape.max[1] <= 1.0)
            && shapes.iter().any(|shape| {
                shape.min[0] <= 0.5
                    && shape.max[0] >= 0.5
                    && shape.min[2] <= 0.5
                    && shape.max[2] >= 0.5
            })
            && !matches!(
                floor.name,
                "magma_block"
                    | "cactus"
                    | "campfire"
                    | "soul_campfire"
                    | "powder_snow"
                    | "pointed_dripstone"
            )
            && at(pos).is_some_and(|(_, s)| s.air)
            && at(pos.up()).is_some_and(|(_, s)| s.air)
    }

    /// Only natural world spawn selection needs this extra clearance. Beds
    /// and explicit /setworldspawn locations may be in small rooms.
    fn clear_spawn_area(chunk: &ChunkData, pos: BlockPos) -> bool {
        if !(-63..=317).contains(&pos.0.y) {
            return false;
        }
        for dx in -1..=1 {
            for dz in -1..=1 {
                let p = BlockPos(pos.0.add_raw(dx, 0, dz));
                let (key, rel) = p.chunk_and_chunk_relative_position();
                if key != chunk.position || !Self::supported_landing(chunk, p) {
                    return false;
                }
                let Some((floor, state)) = chunk
                    .get_block(p.down().chunk_and_chunk_relative_position().1.into())
                    .and_then(get_block_and_state_by_state_id)
                else {
                    return false;
                };
                if state.is_liquid
                    || floor.name.ends_with("_leaves")
                    || floor.name.ends_with("_log")
                    || floor.name.ends_with("_ice")
                    || floor.name == "ice"
                    || !pumpkin_world::block::registry::collision_shapes(state.id)
                        .unwrap_or_default()
                        .iter()
                        .any(|s| {
                            s.min[0] <= 0.
                                && s.max[0] >= 1.
                                && s.min[2] <= 0.
                                && s.max[2] >= 1.
                                && s.max[1] == 1.
                        })
                {
                    return false;
                }
                if !chunk
                    .get_block(rel.add_raw(0, 2, 0).into())
                    .and_then(get_state_by_state_id)
                    .is_some_and(|s| s.air)
                {
                    return false;
                }
            }
        }
        true
    }

    /// Search the nine local chunks first, then sample larger rings. The cap
    /// avoids generating an entire ocean just to find a shoreline.
    async fn find_spawn_surface(&self, origin: BlockPos) -> Option<BlockPos> {
        let border = self.worldborder.lock().await.clone();
        let base = origin.chunk_and_chunk_relative_position().0;
        let mut best = None;
        let mut distance = i64::MAX;
        for radius in [0, 1, 2, 4, 8, 16, 32, 64, 128] {
            for dx in -1i32..=1 {
                for dz in -1i32..=1 {
                    if (dx == 0 && dz == 0) != (radius == 0) {
                        continue;
                    }
                    let x0 = (base.x + dx * radius) * 16;
                    let z0 = (base.z + dz * radius) * 16;
                    if x0.abs() >= 30_000_000 || z0.abs() >= 30_000_000 {
                        continue;
                    }
                    let Ok(chunk) = self.get_chunk(&BlockPos::new(x0, 0, z0)).await else {
                        continue;
                    };
                    let data = chunk.read().await;

                    // Leave a margin so the entire landing is in the first chunk.
                    for x in x0 + 1..x0 + 15 {
                        for z in z0 + 1..z0 + 15 {
                            let d =
                                i64::from(x - origin.0.x).pow(2) + i64::from(z - origin.0.z).pow(2);
                            if d >= distance {
                                continue;
                            }
                            let y = if matches!(self.dimension_type, DimensionType::TheNether) {
                                let Some(h) = (3..=100).rev().find(|&h| {
                                    Self::supported_landing(&data, BlockPos::new(x, h, z))
                                }) else {
                                    continue;
                                };
                                h
                            } else {
                                Self::top_block_in_chunk(&data, x, z) + 1
                            };
                            if !(-63..319).contains(&y) {
                                continue;
                            }
                            let pos = BlockPos::new(x, y, z);
                            if !border.contains_block(&pos) {
                                continue;
                            }
                            if Self::clear_spawn_area(&data, pos) {
                                if d == 0 {
                                    return Some(pos);
                                }
                                best = Some(pos);
                                distance = d;
                            }
                        }
                    }
                }
            }
            if radius >= 1 && best.is_some() {
                break;
            }
        }
        best
    }

    // Last resort for a new world with no reachable dry surface. Build only
    // in empty air and validate all nine cells before publishing the change.
    async fn initial_spawn_platform(self: &Arc<Self>, origin: BlockPos) -> Option<BlockPos> {
        let mut y = self.sea_level;
        for dx in -1..=1 {
            for dz in -1..=1 {
                y = y.max(
                    self.get_top_block(Vector2::new(origin.0.x + dx, origin.0.z + dz))
                        .await
                        + 1,
                );
            }
        }
        if !(-64..318).contains(&y) {
            return None;
        }
        let mut observed = HashMap::new();
        let mut writes = Vec::new();
        for dx in -1..=1 {
            for dz in -1..=1 {
                let at = BlockPos::new(origin.0.x + dx, y, origin.0.z + dz);
                if !self.worldborder.lock().await.contains_block(&at) {
                    return None;
                }
                let state = self.get_block_state(&at).await.ok()?;
                if !state.air {
                    return None;
                }
                observed.insert(at, state.id);
                writes.push((at, Block::STONE.default_state_id));
            }
        }
        if !self
            .commit_block_group(
                &observed,
                &writes,
                BlockFlags::NOTIFY_LISTENERS | BlockFlags::SKIP_BLOCK_ADDED_CALLBACK,
            )
            .await
        {
            return None;
        }
        let pos = BlockPos::new(origin.0.x, y + 1, origin.0.z);
        self.safe_spawn_at(pos).await.then_some(pos)
    }

    pub(crate) async fn initialize_spawn(self: &Arc<Self>) {
        let mut info = self.level.level_info.clone();
        if info.pumpkin_custom_spawn || self.custom_spawn.load().is_some() {
            return;
        }
        let origin = BlockPos::new(info.spawn_x, info.spawn_y, info.spawn_z);
        let p = match self.find_spawn_surface(origin).await {
            Some(pos) => pos,
            None => {
                log::warn!("No dry terrain found, trying a small spawn platform.");
                let Some(pos) = self.initial_spawn_platform(origin).await else {
                    log::error!("Failed to establish an initial spawn. Retaining world anchor.");
                    return;
                };
                pos
            }
        };
        self.custom_spawn.store(Some((p, info.spawn_angle)));
        info.spawn_x = p.0.x;
        info.spawn_y = p.0.y;
        info.spawn_z = p.0.z;
        info.pumpkin_custom_spawn = true;
        if let Err(err) = self.level.checkpoint(info).await {
            log::warn!("Cannot checkpoint initial spawn yet, will retry with normal saves: {err}");
        }
        log::info!("Selected world spawn at {} {} {}", p.0.x, p.0.y, p.0.z);
    }

    pub(crate) async fn safe_world_spawn(&self) -> Option<Vector3<f64>> {
        let anchor = self.world_spawn_position().await;
        let origin = BlockPos::floored(anchor.x, anchor.y, anchor.z);
        let radius = self
            .gamerules
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .spawn_radius
            .clamp(0, 1000);
        if radius > 0 && self.dimension_type.name().path == "overworld" {
            let width = radius * 2 + 1;
            let area = width * width;
            let start = (rand::random::<u32>() % area as u32) as i32;
            // A power-of-two step visits distinct columns in an odd-sized square.
            let stride = (area as u32 / 3).next_power_of_two() as i32;
            for attempt in 0..area.min(32) {
                let index = (start + attempt * stride) % area;
                let x = origin.0.x + index % width - radius;
                let z = origin.0.z + index / width - radius;
                let y = self.get_top_block(Vector2::new(x, z)).await + 1;
                let candidate = BlockPos::new(x, y, z);
                if self.safe_spawn_at(candidate).await {
                    return Some(candidate.to_f64());
                }
            }
        }
        if self.safe_spawn_at(origin).await {
            return Some(origin.to_f64());
        }
        // Prefer the original island and elevation. Do not change the saved anchor.
        for radius in 1i32..=4 {
            for dy in [0i32, 1, -1, 2, -2, 3, -3, 4, -4] {
                for dx in -radius..=radius {
                    for dz in -radius..=radius {
                        if dx.abs().max(dz.abs()).max(dy.abs()) != radius {
                            continue;
                        }
                        let at = BlockPos(origin.0.add_raw(dx, dy, dz));
                        if self.safe_spawn_at(at).await {
                            log::warn!("Unsafe world spawn {origin:?}, using nearby {at:?}");
                            return Some(at.to_f64());
                        }
                    }
                }
            }
        }
        // If the old landing was flooded or obstructed, keep the compass
        // anchor and use a temporary surface landing for this player.
        if let Some(at) = self.find_spawn_surface(origin).await {
            return Some(at.to_f64());
        }
        log::error!(
            "No safe landing near world spawn {origin:?}. Set a supported spawn with /setworldspawn."
        );
        None
    }

    pub(crate) fn spawn_yaw(&self) -> f32 {
        self.custom_spawn
            .load()
            .map_or(self.level.level_info.spawn_angle, |(_, yaw)| yaw)
    }

    /// Gets the y position of the first non air block from the top down under a single chunk lock.
    pub async fn get_top_block(&self, position: Vector2<i32>) -> i32 {
        let pos = BlockPos::new(position.x, 0, position.z);
        let Ok(chunk) = self.get_chunk(&pos).await else {
            return 319;
        };
        let chunk = chunk.read().await;
        Self::top_block_in_chunk(&chunk, position.x, position.z)
    }

    pub(crate) async fn loaded_top_block(&self, position: Vector2<i32>) -> Option<i32> {
        let chunk_pos = Vector2::new(position.x.div_euclid(16), position.z.div_euclid(16));
        let chunk = self.level.try_get_chunk(chunk_pos)?.value().clone();
        let chunk = chunk.read().await;
        Some(Self::top_block_in_chunk(&chunk, position.x, position.z))
    }

    fn top_block_in_chunk(chunk: &pumpkin_world::chunk::ChunkData, x: i32, z: i32) -> i32 {
        let rx = x.rem_euclid(16);
        let rz = z.rem_euclid(16);
        for y in (-64..=319).rev() {
            let rel = ChunkRelativeBlockCoordinates::from(Vector3::new(rx, y, rz));
            if let Some(id) = chunk.blocks.get_block(rel)
                && let Some(state) = get_state_by_state_id(id)
                && state.air
            {
                continue;
            }
            return y;
        }
        319
    }

    #[expect(clippy::too_many_lines)]
    pub async fn spawn_player(
        &self,
        base_config: &BasicConfiguration,
        player: Arc<Player>,
        server: &Server,
    ) {
        let dimensions: Vec<Identifier> =
            server.dimensions.iter().map(DimensionType::name).collect();

        // This code follows the vanilla packet order
        let entity_id = player.entity_id();
        let gamemode = player.gamemode.load();
        log::debug!(
            "spawning player {}, entity id {}",
            player.gameprofile.name,
            entity_id
        );

        // Send the login packet for our new player
        let resuming = player.client.play_paused();
        let (reduced_debug, respawn_screen, limited_recipes) = {
            let rules = self.gamerules.read().unwrap_or_else(|e| e.into_inner());
            (
                rules.reduced_debug_info,
                !rules.do_immediate_respawn,
                rules.do_limited_crafting,
            )
        };
        let login = CLogin::new(
            entity_id,
            base_config.hardcore,
            &dimensions,
            base_config.max_players.into(),
            base_config.view_distance.get().into(), //  TODO: view distance
            base_config.simulation_distance.get().into(), // TODO: sim view dinstance
            reduced_debug,
            respawn_screen,
            limited_recipes,
            (self.dimension_type as u8).into(),
            self.dimension_type.name(),
            biome::hash_seed(self.level.seed.0 as i64), // seed
            gamemode as u8,
            base_config.default_gamemode as i8,
            false,
            false,
            None,
            0.into(),
            self.sea_level.into(),
            false,
        );
        if resuming {
            player.client.send_control(&login).await;
            player.client.resume_play();
        } else {
            player.client.send_packet_now(&login).await;
        }
        if pumpkin_config::advanced_config().server_links.enabled {
            player.client.send_play_links().await;
        }
        player.abilities.lock().await.set_for_gamemode(gamemode);
        player.send_abilities_update().await;

        // Permissions, i.e. the commands a player may use.
        player.send_permission_lvl_update().await;
        {
            let command_dispatcher = server.command_dispatcher.read().await;
            client_suggestions::send_c_commands_packet(&player, &command_dispatcher).await;
        };

        // Teleport
        let first_join = !player.has_played_before.load(Ordering::Relaxed);
        let (position, yaw, pitch) = if !first_join {
            let position = player.position();
            let yaw = player.living_entity.entity.yaw.load(); //info.spawn_angle;
            let pitch = player.living_entity.entity.pitch.load();

            (position, yaw, pitch)
        } else {
            let Some(position) = self.safe_world_spawn().await else {
                player
                    .client
                    .kick(TextComponent::text(
                        "No safe world spawn. Please contact the server administrator.",
                    ))
                    .await;
                return;
            };
            let yaw = self.spawn_yaw();
            let pitch = 0.0;

            (position, yaw, pitch)
        };

        // Start waiting for level chunks. Sets the "Loading Terrain" screen
        log::debug!("Sending waiting chunks to {}", player.gameprofile.name);
        player
            .client
            .send_packet_now(&CGameEvent::new(GameEvent::StartWaitingChunks, 0.0))
            .await;
        // On a fresh join, publish the floor before the position. Async
        // generation of the remaining view can complete in any order.
        let initial_chunk = if first_join {
            self.send_landing_chunk(
                &player,
                BlockPos::floored(position.x, position.y, position.z),
            )
            .await
        } else {
            None
        };

        let velocity = player.living_entity.entity.velocity.load();

        log::debug!("Sending player teleport to {}", player.gameprofile.name);
        player.request_teleport(position, yaw, pitch).await;

        player.living_entity.last_pos.store(position);

        let gameprofile = &player.gameprofile;
        if !pumpkin_config::advanced_config()
            .entity_tracking_range
            .player_collisions
        {
            use pumpkin_protocol::client::play::{CSetPlayerTeam, TeamInfo, TeamMethod};
            let players: Vec<String> = self
                .players
                .read()
                .await
                .values()
                .map(|p| p.gameprofile.name.clone())
                .collect();
            let info = TeamInfo {
                display_name: TextComponent::text(""),
                friendly_flags: 1,
                name_tag_visibility: "always".to_string(),
                collision_rule: "pushOwnTeam".to_string(),
                color: VarInt(21),
                prefix: TextComponent::text(""),
                suffix: TextComponent::text(""),
            };
            player
                .client
                .enqueue_packet(&CSetPlayerTeam {
                    name: "pumpkin_nopush",
                    method: TeamMethod::Create {
                        info: &info,
                        entities: &players,
                    },
                })
                .await;
            let added = [gameprofile.name.clone()];
            self.broadcast_packet_except(
                &[gameprofile.id],
                &CSetPlayerTeam {
                    name: "pumpkin_nopush",
                    method: TeamMethod::AddEntities(&added),
                },
            )
            .await;
        }
        // Firstly, send an info update to our new player, so they can see their skin
        // and also send their info to everyone else.
        log::debug!("Broadcasting player info for {}", player.gameprofile.name);
        let full_actions = PlayerAction::ADD_PLAYER
            | PlayerAction::INITIALIZE_CHAT
            | PlayerAction::UPDATE_GAME_MODE
            | PlayerAction::UPDATE_LISTED
            | PlayerAction::UPDATE_LATENCY
            | PlayerAction::UPDATE_DISPLAY_NAME
            | PlayerAction::UPDATE_LIST_ORDER
            | PlayerAction::UPDATE_HAT;
        let own_session = player.chat.lock().await.session.clone();
        let own_display = player.display_name.lock().await.clone();
        let own_latency = player.latency.load(std::sync::atomic::Ordering::Relaxed);
        let own_order = player.list_order.load(std::sync::atomic::Ordering::Relaxed);
        let own_hat = player.show_hat.load(std::sync::atomic::Ordering::Relaxed);
        self.broadcast_packet_all(&CPlayerInfoUpdate::new(
            full_actions,
            &[pumpkin_protocol::client::play::Player {
                uuid: gameprofile.id,
                actions: &[
                    PlayerAction::AddPlayer {
                        name: &gameprofile.name,
                        properties: &gameprofile.properties,
                    },
                    PlayerAction::InitializeChat(
                        own_session.as_ref().map(|s| s.as_protocol_data()),
                    ),
                    PlayerAction::UpdateGameMode(VarInt(gamemode as i32)),
                    PlayerAction::UpdateListed(true),
                    PlayerAction::UpdateLatency(VarInt(own_latency)),
                    PlayerAction::UpdateDisplayName(own_display.as_ref()),
                    PlayerAction::UpdateListOrder(VarInt(own_order)),
                    PlayerAction::UpdateHat(own_hat),
                ],
            }],
        ))
        .await;

        // Here, we send all the infos of players who already joined.
        {
            let existing: Vec<Arc<Player>> = self
                .players
                .read()
                .await
                .values()
                .filter(|other| other.gameprofile.id != player.gameprofile.id)
                .cloned()
                .collect();

            if !existing.is_empty() {
                let mut snapshots = Vec::with_capacity(existing.len());
                for other in &existing {
                    snapshots.push((
                        other.gameprofile.id,
                        other.chat.lock().await.session.clone(),
                        other.gamemode.load(),
                        other.latency.load(std::sync::atomic::Ordering::Relaxed),
                        other.display_name.lock().await.clone(),
                        other.list_order.load(std::sync::atomic::Ordering::Relaxed),
                        other.show_hat.load(std::sync::atomic::Ordering::Relaxed),
                    ));
                }
                let action_rows: Vec<[PlayerAction<'_>; 8]> = existing
                    .iter()
                    .zip(snapshots.iter())
                    .map(|(other, (_, session, gm, latency, display, order, hat))| {
                        [
                            PlayerAction::AddPlayer {
                                name: &other.gameprofile.name,
                                properties: &other.gameprofile.properties,
                            },
                            PlayerAction::InitializeChat(
                                session.as_ref().map(|s| s.as_protocol_data()),
                            ),
                            PlayerAction::UpdateGameMode(VarInt(*gm as i32)),
                            PlayerAction::UpdateListed(true),
                            PlayerAction::UpdateLatency(VarInt(*latency)),
                            PlayerAction::UpdateDisplayName(display.as_ref()),
                            PlayerAction::UpdateListOrder(VarInt(*order)),
                            PlayerAction::UpdateHat(*hat),
                        ]
                    })
                    .collect();
                let entries: Vec<pumpkin_protocol::client::play::Player<'_>> = snapshots
                    .iter()
                    .zip(action_rows.iter())
                    .map(
                        |((id, ..), actions)| pumpkin_protocol::client::play::Player {
                            uuid: *id,
                            actions,
                        },
                    )
                    .collect();

                log::debug!("Sending player info to {}", player.gameprofile.name);
                player
                    .client
                    .enqueue_packet(&CPlayerInfoUpdate::new(full_actions, &entries))
                    .await;
            }
        };

        self.scoreboard.lock().await.sync_to_player(&player).await;
        if let Some((header, footer)) = self.tab_list.read().await.as_ref().cloned() {
            player.set_tab_list_header_footer(&header, &footer).await;
        }
        let completions = player.chat.lock().await.completions.clone();
        if !completions.is_empty() {
            player
                .client
                .enqueue_packet(&pumpkin_protocol::client::play::CCustomChatCompletions {
                    action: pumpkin_protocol::client::play::ChatCompletionAction::Set,
                    entries: &completions,
                })
                .await;
        }

        let gameprofile = &player.gameprofile;

        log::debug!("Broadcasting player spawn for {}", player.gameprofile.name);
        // Existing viewers already know this entity after configuration.
        if !resuming {
            self.broadcast_packet_except(
                &[player.gameprofile.id],
                &CSpawnEntity::new(
                    entity_id.into(),
                    gameprofile.id,
                    i32::from(EntityType::PLAYER.id).into(),
                    position,
                    pitch,
                    yaw,
                    yaw,
                    0.into(),
                    velocity,
                ),
            )
            .await;
        }
        // Spawn players for our client.
        self.send_existing_players(&player).await;

        // Entity meta data
        // Set skin parts
        player.send_client_information().await;

        self.worldborder
            .lock()
            .await
            .init_client(&player.client)
            .await;

        // Sends initial time
        player.send_time(self).await;

        // Send initial weather state without holding the weather mutex across chunker::player_join.
        self.send_weather(&player).await;

        // Spawn in initial chunks
        chunker::player_join(&player, initial_chunk).await;

        let bossbars = server
            .bossbars
            .lock()
            .await
            .get_visible_player_bars(&player.gameprofile.id);
        for bossbar in &bossbars {
            player.send_bossbar(bossbar).await;
        }

        player.has_played_before.store(true, Ordering::Relaxed);
        if resuming {
            for entity in self.entities.read().await.values() {
                entity.get_entity().forget_viewer(player.client.id);
            }
        }
        player.send_mobs(self).await;
        player.send_inventory().await;
        player.sync_player_attributes().await;
        player.send_recipe_book().await;
        server.send_server_data(&player).await;
        player.send_advancements(true).await;
        server.sync_tick_state_to_player(&player).await;
        let (immediate_respawn, limited_crafting) = {
            let rules = self.gamerules.read().unwrap_or_else(|e| e.into_inner());
            (rules.do_immediate_respawn, rules.do_limited_crafting)
        };
        if immediate_respawn {
            player
                .client
                .enqueue_packet(&CGameEvent::new(GameEvent::EnabledRespawnScreen, 1.0))
                .await;
        }
        if limited_crafting {
            player
                .client
                .enqueue_packet(&CGameEvent::new(GameEvent::LimitedCrafting, 1.0))
                .await;
        }
        player.send_play_ping().await;
    }

    pub(crate) async fn send_existing_players(&self, player: &Arc<Player>) {
        let id = player.gameprofile.id;
        let existing_players: Vec<_> = self
            .players
            .read()
            .await
            .iter()
            .filter(|(other_id, _)| *other_id != &id)
            .map(|(_, other)| other.clone())
            .collect();
        for existing_player in existing_players {
            let entity = &existing_player.living_entity.entity;
            let pos = entity.pos.load();
            let gameprofile = &existing_player.gameprofile;
            log::debug!("Sending player entities to {}", player.gameprofile.name);
            player
                .client
                .enqueue_packet(&CSpawnEntity::new(
                    existing_player.entity_id().into(),
                    gameprofile.id,
                    i32::from(EntityType::PLAYER.id).into(),
                    pos,
                    entity.pitch.load(),
                    entity.yaw.load(),
                    entity.head_yaw.load(),
                    0.into(),
                    entity.velocity.load(),
                ))
                .await;
            // Late viewers need the existing player's skin layers and dominant arm too.
            let (skin, hand) = {
                let config = existing_player.config.lock().await;
                (config.skin_parts, config.main_hand as u8)
            };
            player
                .client
                .enqueue_packet(&pumpkin_protocol::client::play::CSetEntityMetadata::new(
                    entity.entity_id.into(),
                    vec![
                        0,
                        0,
                        entity.visual_flags() as u8,
                        17,
                        0,
                        skin,
                        18,
                        0,
                        hand,
                        255,
                    ],
                ))
                .await;
        }
    }

    pub(crate) async fn send_weather(&self, player: &Player) {
        let weather_snapshot = {
            let weather = self.weather.lock().await;
            weather.raining.then(|| {
                (
                    weather.rain_level.clamp(0.0, 1.0),
                    weather.thunder_level.clamp(0.0, 1.0),
                )
            })
        };
        if let Some((rain_level, thunder_level)) = weather_snapshot {
            player
                .client
                .enqueue_packet(&CGameEvent::new(GameEvent::BeginRaining, 0.0))
                .await;
            player
                .client
                .enqueue_packet(&CGameEvent::new(GameEvent::RainLevelChange, rain_level))
                .await;
            player
                .client
                .enqueue_packet(&CGameEvent::new(
                    GameEvent::ThunderLevelChange,
                    thunder_level,
                ))
                .await;
        }
    }

    pub async fn send_world_info(
        &self,
        player: &Arc<Player>,
        position: Vector3<f64>,
        yaw: f32,
        pitch: f32,
    ) {
        self.worldborder
            .lock()
            .await
            .init_client(&player.client)
            .await;

        // TODO: World spawn (compass stuff)

        player
            .client
            .send_packet_now(&CGameEvent::new(GameEvent::StartWaitingChunks, 0.0))
            .await;

        let entity = &player.living_entity.entity;

        self.broadcast_packet_except(
            &[player.gameprofile.id],
            // TODO: add velo
            &CSpawnEntity::new(
                entity.entity_id.into(),
                player.gameprofile.id,
                i32::from(EntityType::PLAYER.id).into(),
                position,
                pitch,
                yaw,
                yaw,
                0.into(),
                Vector3::new(0.0, 0.0, 0.0),
            ),
        )
        .await;
        player.send_client_information().await;

        chunker::player_join(player, None).await;
        // Update commands

        player.send_health().await;
    }

    pub async fn explode(self: &Arc<Self>, server: &Server, position: Vector3<f64>, power: f32) {
        self.entity_explosion(server, -1, position, power, false, true, false)
            .await;
    }

    /// A mob source carries its block-griefing decision. The public, source-less
    /// API uses -1 so listeners never confuse it with a live entity.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn entity_explosion(
        self: &Arc<Self>,
        server: &Server,
        entity_id: i32,
        position: Vector3<f64>,
        power: f32,
        mob_source: bool,
        break_blocks: bool,
        charged: bool,
    ) -> bool {
        self.run_explosion(
            server,
            entity_id,
            position,
            power,
            mob_source,
            break_blocks,
            charged,
            false,
        )
        .await
    }

    pub(crate) async fn cart_explosion(
        self: &Arc<Self>,
        server: &Server,
        entity_id: i32,
        position: Vector3<f64>,
        power: f32,
    ) {
        self.run_explosion(
            server,
            entity_id,
            position,
            power,
            false,
            pumpkin_config::advanced_config().gameplay.tnt_block_damage,
            false,
            true,
        )
        .await;
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_explosion(
        self: &Arc<Self>,
        server: &Server,
        entity_id: i32,
        position: Vector3<f64>,
        power: f32,
        mob_source: bool,
        break_blocks: bool,
        charged: bool,
        protect_rails: bool,
    ) -> bool {
        if !power.is_finite() || power <= 0.0 {
            return false;
        }
        let max_power = pumpkin_config::advanced_config().limits.explosion_max_power;
        let power = power.min(max_power);
        if crate::plugin::emit(crate::plugin::gameplay::PreEntityExplodeEvent {
            entity_id,
            position,
            power,
            cancelled: false,
        })
        .await
        .cancelled
        {
            return false;
        }
        let mut explosion = Explosion::new(power, position);
        explosion.protect_rails = protect_rails;
        // Cover must be sampled before the explosion removes any blocks.
        explosion.damage_entities(self, mob_source, charged).await;
        if break_blocks {
            explosion
                .explode(server, self, mob_source, entity_id == -1 && !mob_source)
                .await;
        }
        let particle = if power < 2.0 {
            Particle::Explosion
        } else {
            Particle::ExplosionEmitter
        };
        let sound = IdOr::<SoundEvent>::Id(Sound::EntityGenericExplode as u32);
        let mut inline: [Option<Arc<Player>>; 4] = [None, None, None, None];
        let mut inline_len = 0usize;
        let mut overflow: Vec<Arc<Player>> = Vec::new();
        {
            let players = self.players.read().await;
            for player in players.values() {
                if player.position().squared_distance_to_vec(position) <= 4096.0 {
                    if inline_len < inline.len() {
                        inline[inline_len] = Some(player.clone());
                        inline_len += 1;
                    } else {
                        overflow.push(player.clone());
                    }
                }
            }
        }
        if inline_len > 0 {
            let mut packet_buf = Vec::with_capacity(64);
            let packet = CExplosion::new(position, None, VarInt(particle as i32), sound);
            if let Err(err) = packet.write(&mut packet_buf) {
                log::error!("Failed to serialize CExplosion: {err}");
            } else {
                let packet_data: Bytes = packet_buf.into();
                if inline_len == 1 {
                    inline[0]
                        .take()
                        .unwrap()
                        .client
                        .enqueue_packet_data(packet_data)
                        .await;
                } else {
                    for player in inline.into_iter().take(inline_len).flatten() {
                        player.client.enqueue_packet_data(packet_data.clone()).await;
                    }
                    for player in overflow {
                        player.client.enqueue_packet_data(packet_data.clone()).await;
                    }
                }
            }
        }
        true
    }

    pub async fn respawn_player(&self, player: &Arc<Player>, alive: bool) {
        let old = player.world().await;
        self.respawn_at(player, alive, None, &old).await;
    }

    pub(crate) async fn respawn_at(
        &self,
        player: &Arc<Player>,
        alive: bool,
        anchor: Option<(Vector3<f64>, f32)>,
        death_world: &World,
    ) {
        let chosen = if anchor.is_some() {
            anchor
        } else {
            player.personal_spawn(self).await
        };
        let (position, yaw) = match chosen {
            Some(pair) => pair,
            None => {
                let Some(position) = self.safe_world_spawn().await else {
                    player
                        .send_system_message(&TextComponent::text(
                            "No safe world spawn. Please contact the server administrator.",
                        ))
                        .await;
                    return;
                };
                (position, self.spawn_yaw())
            }
        };
        let last_pos = player.position();
        let previous_world = player.world().await;
        let death_dimension = death_world.dimension_type.name();
        let death_location = BlockPos(Vector3::new(
            last_pos.x.floor() as i32,
            last_pos.y.floor() as i32,
            last_pos.z.floor() as i32,
        ));

        let data_kept = u8::from(alive);

        player.set_client_loaded(false);
        player.reset_watched_chunks(&previous_world).await;
        {
            let entities = previous_world.entities.read().await;
            for entity in entities.values() {
                entity.get_entity().forget_viewer(player.client.id);
            }
        }
        if !std::ptr::eq(Arc::as_ptr(&previous_world), self) {
            let entities = self.entities.read().await;
            for entity in entities.values() {
                entity.get_entity().forget_viewer(player.client.id);
            }
        }

        // TODO: switch world in player entity to new world

        player
            .client
            .send_packet_now(&CRespawn::new(
                (self.dimension_type as u8).into(),
                self.dimension_type.name(),
                biome::hash_seed(self.level.seed.0 as i64), // seed
                player.gamemode.load() as u8,
                player.gamemode.load() as i8,
                false,
                false,
                Some((death_dimension, death_location)),
                0.into(),
                self.sea_level.into(),
                data_kept,
            ))
            .await;

        log::debug!("Sending player abilities to {}", player.gameprofile.name);
        player.send_abilities_update().await;

        player.send_permission_lvl_update().await;

        // Teleport
        let pitch = 0.0;

        log::debug!("Sending player teleport to {}", player.gameprofile.name);
        player.clone().request_teleport(position, yaw, pitch).await;

        player.living_entity.last_pos.store(position);
        if !alive {
            player.hunger_manager.reset();
            player.living_entity.death_time.store(0, Ordering::Relaxed);
            player.reset_survival_state().await;
            player.living_entity.set_health(20.0).await;
        }

        self.send_world_info(player, position, yaw, pitch).await;
        self.send_existing_players(player).await;
        player.send_mobs(self).await;
        player.send_time(self).await;
        self.send_weather(player).await;
        player.send_inventory().await;
        player.sync_player_attributes().await;
        player.last_sent_xp.store(-1, Ordering::Relaxed);
        player.tick_experience().await;
    }

    async fn send_landing_chunk(
        &self,
        player: &Arc<Player>,
        pos: BlockPos,
    ) -> Option<Vector2<i32>> {
        use pumpkin_protocol::client::play::CCenterChunk;
        let key = pos.chunk_and_chunk_relative_position().0;
        // safe_world_spawn already loaded and validated this chunk.
        let chunk = self.get_chunk(&pos).await.ok()?;
        let world = player.world().await.clone();
        send_cancellable! {{
            ChunkSend {world,chunk,cancelled:false};
            'cancelled: {return Some(key);}
        }}
        let chunk = event.chunk;
        let packet = event.world.get_or_build_chunk_packet(key, &chunk).await?;
        player
            .client
            .send_packet_now(&CCenterChunk {
                chunk_x: key.x.into(),
                chunk_z: key.z.into(),
            })
            .await;
        if !player.client.send_landing_data(packet).await {
            return None;
        }
        log::debug!(
            "Sent initial terrain at {}, {} before teleport to {:?}",
            key.x,
            key.z,
            pos
        );
        Some(key)
    }

    // NOTE: This function doesn't actually await on anything, it just spawns two tokio tasks
    /// IMPORTANT: Chunks have to be non-empty
    #[allow(clippy::too_many_lines)]
    fn spawn_world_chunks(
        &self,
        player: Arc<Player>,
        chunks: Vec<Vector2<i32>>,
        center_chunk: Vector2<i32>,
    ) {
        if player
            .client
            .closed
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            log::info!("The connection has closed before world chunks were spawned");
            return;
        }
        #[cfg(debug_assertions)]
        let inst = std::time::Instant::now();

        // Sort such that the first chunks are closest to the center.
        let mut chunks = chunks;
        if player.gamemode.load() == pumpkin_util::GameMode::Spectator
            && !self
                .gamerules
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .spectators_generate_chunks
        {
            chunks.retain(|key| self.level.try_get_chunk(*key).is_some());
        }
        chunks.sort_unstable_by_key(|pos| {
            let rel_x = pos.x - center_chunk.x;
            let rel_z = pos.z - center_chunk.z;
            rel_x * rel_x + rel_z * rel_z
        });

        let mut receiver = self.receive_chunks(chunks);
        let level = self.level.clone();

        player.clone().spawn_task(async move {
            'main: loop {
                let recv_result = tokio::select! {
                    () = player.client.await_close_interrupt() => {
                        log::debug!("Canceling player packet processing");
                        None
                    },
                    recv_result = receiver.recv() => {
                        recv_result
                    }
                };

                let Some((chunk, first_load)) = recv_result else {
                    break;
                };

                let position = chunk.read().await.position;
                // Outstanding requests can complete after a dimension transfer.
                if !Arc::ptr_eq(&player.world().await.level,&level){continue 'main;}
                #[cfg(debug_assertions)]
                if position == (0, 0).into() {
                    use pumpkin_protocol::client::play::CChunkData;
                    let binding = chunk.read().await;
                    let packet = CChunkData::new(&binding);
                    let mut test = Vec::new();
                    packet.write_packet_data(&mut test).unwrap();
                    let len = test.len();
                    log::debug!(
                        "Chunk packet size: {}B {}KB {}MB",
                        len,
                        len / 1024,
                        len / (1024 * 1024)
                    );
                }

                let (world, chunk) = if level.is_chunk_watched(&position) {
                    (player.world().await.clone(), chunk)
                } else {
                    send_cancellable! {{
                        ChunkSave {
                            world: player.world().await.clone(),
                            chunk,
                            cancelled: false,
                        };

                        'after: {
                            log::trace!(
                                "Received chunk {:?}, but it is no longer watched... cleaning",
                                &position
                            );
                            level.clean_chunk(&position).await;
                            continue 'main;
                        }
                    }};
                    (event.world, event.chunk)
                };

                let (world, chunk) = if first_load {
                    send_cancellable! {{
                        ChunkLoad {
                            world,
                            chunk,
                            cancelled: false,
                        };

                        'cancelled: {
                            continue 'main;
                        }
                    }}
                    (event.world, event.chunk)
                } else {
                    (world, chunk)
                };

                if !chunk.read().await.generation.markers.is_empty(){world.queue_structures(position);}
                if !player.client.closed.load(Ordering::Relaxed) {
                    send_cancellable! {{
                        ChunkSend {
                            world,
                            chunk: chunk.clone(),
                            cancelled: false,
                        };

                        'after: {
                            let mut chunk_manager = player.chunk_manager.lock().await;
                            if Arc::ptr_eq(&player.world().await.level,&level)&&player.watched_section.load().is_within_distance(position.x,position.z)&&!chunk_manager.is_chunk_pending(&position){chunk_manager.push_chunk(position,chunk);}
                        }
                    }};
                }
            }

            #[cfg(debug_assertions)]
            log::debug!("Chunks queued after {}ms", inst.elapsed().as_millis());
        });
    }

    /// Gets a `Player` by an entity id
    pub async fn get_player_by_id(&self, id: EntityId) -> Option<Arc<Player>> {
        for player in self.players.read().await.values() {
            if player.entity_id() == id {
                return Some(player.clone());
            }
        }
        None
    }

    /// Gets an entity by an entity id
    pub async fn get_entity_by_id(&self, id: EntityId) -> Option<Arc<dyn EntityBase>> {
        self.entities.read().await.by_id(id).cloned()
    }

    /// Gets a `Player` by a username
    pub async fn get_player_by_name(&self, name: &str) -> Option<Arc<Player>> {
        for player in self.players.read().await.values() {
            if player.gameprofile.name.eq_ignore_ascii_case(name) {
                return Some(player.clone());
            }
        }
        None
    }

    /// Retrieves a player by their unique UUID.
    ///
    /// This function searches the world's active player list for a player with the specified UUID.
    /// If found, it returns an `Arc<Player>` reference to the player. Otherwise, it returns `None`.
    ///
    /// # Arguments
    ///
    /// * `id`: The UUID of the player to retrieve.
    ///
    /// # Returns
    ///
    /// An `Option<Arc<Player>>` containing the player if found, or `None` if not.
    pub async fn get_player_by_uuid(&self, id: uuid::Uuid) -> Option<Arc<Player>> {
        return self.players.read().await.get(&id).cloned();
    }

    /// Gets a list of players whose location equals the given position in the world.
    ///
    /// It iterates through the players in the world and checks their location. If the player's location matches the
    /// given position, it will add this to a `Vec` which it later returns. If no
    /// player was found in that position, it will just return an empty `Vec`.
    ///
    /// # Arguments
    ///
    /// * `position`: The position the function will check.
    pub async fn get_players_by_pos(&self, position: BlockPos) -> HashMap<uuid::Uuid, Arc<Player>> {
        self.players
            .read()
            .await
            .iter()
            .filter_map(|(uuid, player)| {
                let player_block_pos = player.living_entity.entity.block_pos.load().0;
                (position.0.x == player_block_pos.x
                    && position.0.y == player_block_pos.y
                    && position.0.z == player_block_pos.z)
                    .then(|| (*uuid, Arc::clone(player)))
            })
            .collect::<HashMap<uuid::Uuid, Arc<Player>>>()
    }

    /// Gets the nearby players around a given world position.
    /// It "creates" a sphere and checks if whether players are inside
    /// and returns a `HashMap` where the UUID is the key and the `Player`
    /// object is the value.
    ///
    /// # Arguments
    /// * `pos`: The center of the sphere.
    /// * `radius`: The radius of the sphere. The higher the radius,
    ///             the more area will be checked (in every direction).
    pub async fn get_nearby_players(
        &self,
        pos: Vector3<f64>,
        radius: f64,
    ) -> HashMap<uuid::Uuid, Arc<Player>> {
        let players = self.players.read().await;
        Self::players_in_radius(&players, pos, radius)
            .map(|(id, player, _)| (*id, player.clone()))
            .collect()
    }

    // Sample each position once. Never hold the world read lock across a callback or await.
    fn players_in_radius(
        players: &HashMap<uuid::Uuid, Arc<Player>>,
        pos: Vector3<f64>,
        radius: f64,
    ) -> impl Iterator<Item = (&uuid::Uuid, &Arc<Player>, f64)> {
        let radius_squared = radius.powi(2);
        players.iter().filter_map(move |(id, player)| {
            let distance = player.position().squared_distance_to_vec(pos);
            (distance <= radius_squared).then_some((id, player, distance))
        })
    }

    pub(crate) async fn nearby_player_list(
        &self,
        pos: Vector3<f64>,
        radius: f64,
    ) -> Vec<Arc<Player>> {
        let players = self.players.read().await;
        Self::players_in_radius(&players, pos, radius)
            .map(|(_, player, _)| player.clone())
            .collect()
    }

    pub(crate) async fn has_nearby_player(&self, pos: Vector3<f64>, radius: f64) -> bool {
        let players = self.players.read().await;
        Self::players_in_radius(&players, pos, radius)
            .next()
            .is_some()
    }

    pub async fn get_closest_player(&self, pos: Vector3<f64>, radius: f64) -> Option<Arc<Player>> {
        let players = self.players.read().await;
        Self::players_in_radius(&players, pos, radius)
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(_, player, _)| player.clone())
    }

    /// Adds a player to the world and broadcasts a join message if enabled.
    ///
    /// This function takes a player's UUID and an `Arc<Player>` reference.
    /// It inserts the player into the world's `current_players` map using the UUID as the key.
    /// Additionally, it broadcasts a join message to all connected players in the world.
    ///
    /// # Arguments
    ///
    /// * `uuid`: The unique UUID of the player to add.
    /// * `player`: An `Arc<Player>` reference to the player object.
    pub async fn add_player(&self, uuid: uuid::Uuid, player: Arc<Player>) -> bool {
        {
            let mut current_players = self.players.write().await;
            if current_players.contains_key(&uuid)
                || current_players.values().any(|existing| {
                    existing
                        .gameprofile
                        .name
                        .eq_ignore_ascii_case(&player.gameprofile.name)
                })
            {
                return false;
            }
            current_players.insert(uuid, player.clone());
        }

        let current_players = self.players.clone();
        player.clone().spawn_task(async move {
            let msg_comp = TextComponent::translate(
                "multiplayer.player.joined",
                [TextComponent::text(player.gameprofile.name.clone())],
            )
            .color_named(NamedColor::Yellow);
            let event = PlayerJoinEvent::new(player.clone(), msg_comp);

            let event = PLUGIN_MANAGER
                .lock()
                .await
                .fire::<PlayerJoinEvent>(event)
                .await;

            if !event.cancelled {
                let players: Vec<Arc<Player>> =
                    current_players.read().await.values().cloned().collect();
                for player in players {
                    player.send_system_message(&event.join_message).await;
                }
                log::info!("{}", event.join_message.clone().to_pretty_console());
            }
        });
        true
    }

    /// Removes a player from the world and broadcasts a disconnect message if enabled.
    ///
    /// This function removes a player from the world based on their `Player` reference.
    /// It performs the following actions:
    ///
    /// 1. Removes the player from the `current_players` map using their UUID.
    /// 2. Broadcasts a `CRemovePlayerInfo` packet to all connected players to inform them about the player leaving.
    /// 3. Removes the player's entity from the world using its entity ID.
    /// 4. Optionally sends a disconnect message to all other players notifying them about the player leaving.
    ///
    /// # Arguments
    ///
    /// * `player`: A reference to the `Player` object to be removed.
    /// * `fire_event`: A boolean flag indicating whether to fire a `PlayerLeaveEvent` event.
    ///
    /// # Notes
    ///
    /// - This function assumes `broadcast_packet_expect` and `remove_entity` are defined elsewhere.
    /// - The disconnect message sending is currently optional. Consider making it a configurable option.
    pub async fn remove_player(&self, player: &Arc<Player>, fire_event: bool) {
        if self
            .players
            .write()
            .await
            .remove(&player.gameprofile.id)
            .is_none()
        {
            return;
        }
        let uuid = player.gameprofile.id;
        if !pumpkin_config::advanced_config()
            .entity_tracking_range
            .player_collisions
        {
            let removed = [player.gameprofile.name.clone()];
            self.broadcast_packet_except(
                &[uuid],
                &pumpkin_protocol::client::play::CSetPlayerTeam {
                    name: "pumpkin_nopush",
                    method: pumpkin_protocol::client::play::TeamMethod::RemoveEntities(&removed),
                },
            )
            .await;
        }
        self.broadcast_packet_except(
            &[player.gameprofile.id],
            &CRemovePlayerInfo::new(1.into(), &[uuid]),
        )
        .await;
        self.broadcast_packet_all(&CRemoveEntities::new(&[player.entity_id().into()]))
            .await;

        if fire_event {
            let msg_comp = TextComponent::translate(
                "multiplayer.player.left",
                [TextComponent::text(player.gameprofile.name.clone())],
            )
            .color_named(NamedColor::Yellow);
            let event = PlayerLeaveEvent::new(player.clone(), msg_comp);

            let event = PLUGIN_MANAGER
                .lock()
                .await
                .fire::<PlayerLeaveEvent>(event)
                .await;

            if !event.cancelled {
                let players: Vec<Arc<Player>> =
                    self.players.read().await.values().cloned().collect();
                for player in players {
                    player.send_system_message(&event.leave_message).await;
                }
                log::info!("{}", event.leave_message.clone().to_pretty_console());
            }
        }
    }

    pub fn create_entity(
        self: &Arc<Self>,
        position: Vector3<f64>,
        entity_type: EntityType,
    ) -> Entity {
        let uuid = uuid::Uuid::new_v4();
        Entity::new(uuid, self.clone(), position, entity_type, false)
    }

    /// Adds an entity to the world.
    // A cure replaces a zombie in the same chunk. Only the total cap gets a credit.
    pub(crate) fn can_admit(
        entities: &EntityRegistry,
        entity: &dyn EntityBase,
        replacing: Option<i32>,
    ) -> bool {
        let base = entity.get_entity();
        let cfg = pumpkin_config::advanced_config();
        let chunk = base.chunk_pos.load();
        if cfg.limits.max_entities_per_chunk > 0
            && entities.len() >= cfg.limits.max_entities_per_chunk
            && entities
                .values()
                .filter(|other| {
                    let e = other.get_entity();
                    Some(e.entity_id) != replacing && e.chunk_pos.load() == chunk
                })
                .take(cfg.limits.max_entities_per_chunk)
                .count()
                >= cfg.limits.max_entities_per_chunk
        {
            return false;
        }
        if cfg.limits.max_items_per_chunk > 0
            && entity.dropped_item().is_some()
            && entities.items().len() >= cfg.limits.max_items_per_chunk
            && entities
                .of_type(EntityType::ITEM)
                .filter(|other| {
                    other.dropped_item().is_some() && other.get_entity().chunk_pos.load() == chunk
                })
                .take(cfg.limits.max_items_per_chunk)
                .count()
                >= cfg.limits.max_items_per_chunk
        {
            return false;
        }
        if entity.mob().is_some() {
            let name = base.entity_type.resource_name;
            if let Some((_, limit)) = cfg
                .chunk_mob_limits
                .0
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
            {
                if *limit == 0
                    || entities.ids_of(base.entity_type).len() >= *limit
                        && entities
                            .of_type(base.entity_type)
                            .filter(|other| other.get_entity().chunk_pos.load() == chunk)
                            .take(*limit)
                            .count()
                            >= *limit
                {
                    return false;
                }
            }
        }

        true
    }
    pub async fn spawn_entity(&self, entity: Arc<dyn EntityBase>) -> bool {
        self.insert_entity(entity, false).await
    }
    pub(crate) async fn insert_entity(&self, entity: Arc<dyn EntityBase>, restoring: bool) -> bool {
        let base = entity.get_entity();
        if !pumpkin_config::advanced_config()
            .minecarts
            .enabled(base.entity_type.resource_name)
        {
            return false;
        }
        if matches!(
            base.entity_type.resource_name,
            "villager" | "zombie_villager"
        ) {
            self.villager_origin(base).await;
        }
        if self.merge_drop(entity.as_ref()).await {
            return true;
        }
        {
            let mut entities = self.entities.write().await;
            if !restoring && !Self::can_admit(&entities, entity.as_ref(), None) {
                return false;
            }
            if entities.insert(base.entity_uuid, entity.clone()).is_none()
                && base.entity_type.resource_name == "hopper_minecart"
            {
                self.hopper_minecart_count
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        }
        self.publish_spawn(entity.as_ref()).await;
        true
    }
    pub(crate) async fn publish_spawn(&self, entity: &dyn EntityBase) {
        let e = entity.get_entity();
        let cfg = &pumpkin_config::advanced_config().entity_tracking_range;
        let pos = e.pos.load();
        let chunk_x = pos.x.floor() as i32 >> 4;
        let chunk_z = pos.z.floor() as i32 >> 4;
        let enter_dist = f64::from(e.tracking_distance_with(cfg));
        let replay = e.item_traits.get().is_some()
            || e.has_custom_name()
            || matches!(
                e.entity_type.resource_name,
                "command_block_minecart" | "villager"
            );

        let mut inline: [Option<Arc<Player>>; 4] = [None, None, None, None];
        let mut inline_len = 0usize;
        let mut overflow: Vec<Arc<Player>> = Vec::new();
        {
            let players = self.players.read().await;
            for p in players.values() {
                if crate::entity::tracker::visible_at_chunk(
                    e,
                    p,
                    pos,
                    chunk_x,
                    chunk_z,
                    enter_dist,
                    cfg.enabled,
                ) {
                    if inline_len < inline.len() {
                        inline[inline_len] = Some(p.clone());
                        inline_len += 1;
                    } else {
                        overflow.push(p.clone());
                    }
                }
            }
        }
        for p in inline.into_iter().take(inline_len).flatten() {
            crate::entity::tracker::watch(entity, &p, replay).await;
        }
        for p in overflow {
            crate::entity::tracker::watch(entity, &p, replay).await;
        }
    }
    pub async fn remove_entity(&self, entity: &Entity) {
        if self
            .entities
            .write()
            .await
            .remove(&entity.entity_uuid)
            .is_some()
        {
            if entity.entity_type.resource_name == "hopper_minecart" {
                self.hopper_minecart_count
                    .fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
            } else if entity.entity_type.resource_name == "command_block_minecart" {
                self.admin
                    .write()
                    .await
                    .command_minecarts
                    .remove(&entity.entity_uuid);
            }
        }
        entity.release_leash(None).await;
        entity.forget_all().await;
    }

    pub async fn set_block_breaking(&self, from: &Entity, location: BlockPos, progress: i32) {
        self.broadcast_packet_except(
            &[from.entity_uuid],
            &CSetBlockDestroyStage::new(from.entity_id.into(), location, progress as i8),
        )
        .await;
    }

    /// Sets a block
    pub(crate) fn compact_dimension(&self) -> bool {
        matches!(
            self.dimension_type,
            DimensionType::TheNether | DimensionType::TheEnd
        )
    }
    pub(crate) fn valid_height(&self, y: i32) -> bool {
        if self.compact_dimension() {
            (0..256).contains(&y)
        } else {
            (-64..320).contains(&y)
        }
    }
    pub async fn set_block_state(
        self: &Arc<Self>,
        position: &BlockPos,
        block_state_id: u16,
        flags: BlockFlags,
    ) -> u16 {
        self.write_block_state(position, block_state_id, flags, None, None, None)
            .await
            .0
    }

    /// Commit only if the snapshot used to decide this action is still current.
    pub(crate) async fn replace_block_state(
        self: &Arc<Self>,
        position: &BlockPos,
        expected: u16,
        next: u16,
        flags: BlockFlags,
    ) -> bool {
        self.write_block_state(position, next, flags, Some(expected), None, None)
            .await
            .1
    }

    pub(crate) async fn place_with_contents(
        self: &Arc<Self>,
        pos: &BlockPos,
        next: u16,
        expected: u16,
        placed: crate::block::interactive::Contents,
    ) -> bool {
        self.write_block_state(
            pos,
            next,
            BlockFlags::NOTIFY_ALL,
            Some(expected),
            Some(Placement::Contents(placed)),
            None,
        )
        .await
        .1
    }
    pub(crate) async fn place_aquatic_bucket(
        self: &Arc<Self>,
        pos: &BlockPos,
        expected: u16,
        mob: Arc<dyn EntityBase>,
    ) -> bool {
        self.write_block_state(
            pos,
            Block::WATER.default_state_id,
            BlockFlags::NOTIFY_ALL,
            Some(expected),
            Some(Placement::AquaticMob(mob)),
            None,
        )
        .await
        .1
    }

    async fn write_block_state(
        self: &Arc<Self>,
        position: &BlockPos,
        block_state_id: u16,
        flags: BlockFlags,
        expected: Option<u16>,
        placement: Option<Placement>,
        capture: Option<&mut block::DropContext>,
    ) -> (u16, bool, bool) {
        if !self.valid_height(position.0.y) {
            return (block_state_id, false, false);
        }
        let Ok(chunk) = self.get_chunk(position).await else {
            // No backing chunk was loaded. Never create a replacement on a write.
            return (block_state_id, false, false);
        };
        let (chunk_pos, relative) = position.chunk_and_chunk_relative_position();
        let relative = ChunkRelativeBlockCoordinates::from(relative);
        let mut chunk = chunk.write().await;
        let replaced_block_state_id = chunk
            .blocks
            .get_block(relative)
            .unwrap_or(Block::AIR.default_state_id);
        if expected.is_some_and(|id| id != replaced_block_state_id) {
            return (replaced_block_state_id, false, false);
        }
        let block_state_id = bubbles::resolve(&chunk.blocks, relative, block_state_id);
        if replaced_block_state_id == block_state_id
            && !matches!(&placement, Some(Placement::AquaticMob(_)))
        {
            return (block_state_id, false, false);
        }
        // A bucket must commit both changes before observers can see either.
        // Never wait for the entity registry while holding the chunk lock.
        let (placed, aquatic) = match placement {
            Some(Placement::Contents(data)) => (Some(data), None),
            Some(Placement::AquaticMob(mob)) => (None, Some(mob)),
            None => (None, None),
        };
        let mut registry = if let Some(mob) = &aquatic {
            let Ok(entities) = self.entities.try_write() else {
                return (replaced_block_state_id, false, false);
            };
            let base = mob.get_entity();
            if base.chunk_pos.load() != chunk_pos
                || entities.contains_key(&base.entity_uuid)
                || !Self::can_admit(&entities, mob.as_ref(), None)
            {
                return (replaced_block_state_id, false, false);
            }
            Some(entities)
        } else {
            None
        };
        // A bucket released into an existing source only adds the mob.
        if replaced_block_state_id == block_state_id
            && let (Some(entities), Some(mob)) = (&mut registry, &aquatic)
        {
            entities.insert(mob.get_entity().entity_uuid, mob.clone());
            drop(registry);
            drop(chunk);
            self.publish_spawn(mob.as_ref()).await;
            return (replaced_block_state_id, true, false);
        }
        chunk.dirty = true;
        self.invalidate_chunk_cache(chunk_pos);

        let old_block = Block::from_state_id(replaced_block_state_id);
        let new_block = Block::from_state_id(block_state_id);
        let mut released = old_block
            .as_ref()
            .zip(new_block.as_ref())
            .and_then(|(old, new)| self.devices.replace(*position, old, new, placed));
        if let (Some(contents), Some(context)) = (&mut released, capture)
            && !old_block
                .as_ref()
                .is_some_and(|b| b.name.ends_with("shulker_box"))
        {
            contents.capture(context);
        }
        // Both halves share the same column and chunk lock. A concurrent break
        // of the second half must fail its expected-state check, even across sections.
        let paired = old_block
            .as_ref()
            .filter(|old| {
                matches!(old.name, "tall_grass" | "large_fern" | "pitcher_crop")
                    && new_block.as_ref().is_some_and(|new| new.id != old.id)
            })
            .and_then(|old| {
                let lower =
                    crate::block::fixtures::prop(old, replaced_block_state_id, "half") == "lower";
                let other = if lower {
                    position.up()
                } else {
                    position.down()
                };
                if !(-64..320).contains(&other.0.y) {
                    return None;
                }
                let rel = ChunkRelativeBlockCoordinates::from(
                    other.chunk_and_chunk_relative_position().1,
                );
                let other_id = chunk.blocks.get_block(rel)?;
                if Block::from_state_id(other_id)?.id != old.id
                    || crate::block::fixtures::prop(old, other_id, "half")
                        != if lower { "upper" } else { "lower" }
                {
                    return None;
                }
                chunk.set_block(rel, Block::AIR.default_state_id);
                Some(other)
            });
        chunk.set_block(relative, block_state_id);
        if let (Some(entities), Some(mob)) = (&mut registry, &aquatic) {
            entities.insert(mob.get_entity().entity_uuid, mob.clone());
        }
        drop(registry);
        let mut changes = self.unsent_block_changes.lock().await;
        changes.insert(*position, block_state_id);
        if let Some(other) = paired {
            changes.insert(other, Block::AIR.default_state_id);
        }
        let mut above = *position;
        bubbles::propagate(
            &mut chunk.blocks,
            relative,
            replaced_block_state_id,
            block_state_id,
            |state| {
                above = above.up();
                changes.insert(above, state);
            },
        );
        drop(changes);
        drop(chunk);
        if let Some(mob) = aquatic {
            self.publish_spawn(mob.as_ref()).await;
        }

        self.finish_block_change(
            BlockChange {
                position: *position,
                old: replaced_block_state_id,
                new: block_state_id,
                released,
                paired,
            },
            flags,
        )
        .await;
        (replaced_block_state_id, true, paired.is_some())
    }

    // Run listeners and secondary effects only after the chunk locks are released.
    async fn finish_block_change(self: &Arc<Self>, change: BlockChange, flags: BlockFlags) {
        let BlockChange {
            position,
            old: replaced_block_state_id,
            new: block_state_id,
            mut released,
            paired,
        } = change;
        let position = &position;
        let Some(old_block) = Block::from_state_id(replaced_block_state_id) else {
            return;
        };
        let Some(new_block) = Block::from_state_id(block_state_id) else {
            return;
        };

        let old_light_props =
            pumpkin_world::block::registry::get_light_props_by_state_id(replaced_block_state_id);
        let new_light_props =
            pumpkin_world::block::registry::get_light_props_by_state_id(block_state_id);
        if old_light_props != new_light_props
            || pumpkin_world::block::registry::get_face_occlusion_by_state_id(
                replaced_block_state_id,
            ) != pumpkin_world::block::registry::get_face_occlusion_by_state_id(block_state_id)
        {
            self.mark_light_change(*position).await;
        }

        if let Some(other) = paired
            && flags.contains(BlockFlags::NOTIFY_NEIGHBORS)
        {
            self.update_neighbors(&other, None).await;
        }
        let shulker_copied = if old_block.name.ends_with("shulker_box") {
            released
                .as_mut()
                .map(crate::block::interactive::Contents::take_copied)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        if let Some(contents) = released {
            contents.spill(self, *position).await;
        }
        if old_block != new_block {
            self.admin.write().await.blocks.remove(position);
            if old_block.name == "spawner" {
                self.spawners.lock().await.remove(position);
            }
            if old_block.name.ends_with("_sign") {
                self.signs.lock().await.remove(position);
            }
            if old_block.name == "beacon" {
                self.remove_beacon(position);
            }
            if old_block.name.ends_with("_bed") {
                let other = crate::block::fixtures::other_half(
                    &old_block,
                    replaced_block_state_id,
                    *position,
                );
                if let Some(other) = other
                    && self
                        .get_block(&other)
                        .await
                        .is_ok_and(|b| b.id == old_block.id)
                {
                    Box::pin(self.set_block_state(
                        &other,
                        Block::AIR.default_state_id,
                        BlockFlags::NOTIFY_ALL,
                    ))
                    .await;
                }
            }
            if old_block.name.ends_with("shulker_box")
                || matches!(
                    old_block.name,
                    "chest"
                        | "trapped_chest"
                        | "hopper"
                        | "dispenser"
                        | "dropper"
                        | "barrel"
                        | "crafter"
                        | "furnace"
                        | "smoker"
                        | "blast_furnace"
                        | "brewing_stand"
                )
            {
                self.remove_storage(*position, &old_block, flags, shulker_copied)
                    .await;
            }
        }
        let block_moved = flags.contains(BlockFlags::MOVED);

        // WorldChunk.java line 310
        if old_block != new_block && (flags.contains(BlockFlags::NOTIFY_NEIGHBORS) || block_moved) {
            self.block_registry
                .on_state_replaced(
                    self,
                    &old_block,
                    *position,
                    replaced_block_state_id,
                    block_moved,
                )
                .await;
        }

        let Ok(block_state) = self.get_block_state(position).await else {
            return;
        };

        // WorldChunk.java line 318
        if !flags.contains(BlockFlags::SKIP_BLOCK_ADDED_CALLBACK) && new_block != old_block {
            self.block_registry
                .on_placed(
                    self,
                    &new_block,
                    block_state_id,
                    position,
                    replaced_block_state_id,
                    block_moved,
                )
                .await;
        }

        // Ig they do this cause it could be modified in chunkPos.setBlockState?
        if block_state.id == block_state_id {
            if flags.contains(BlockFlags::NOTIFY_LISTENERS) {
                // Mob AI update
            }

            if flags.contains(BlockFlags::NOTIFY_NEIGHBORS) {
                self.update_neighbors(position, None).await;
                if crate::block::blocks::redstone::comparator::has_comparator_output(old_block.name)
                    || crate::block::blocks::redstone::comparator::has_comparator_output(
                        new_block.name,
                    )
                {
                    self.update_comparators(position).await;
                }
            }

            if !flags.contains(BlockFlags::FORCE_STATE) {
                let mut new_flags = flags;
                new_flags.remove(BlockFlags::NOTIFY_NEIGHBORS);
                new_flags.remove(BlockFlags::NOTIFY_LISTENERS);
                self.block_registry
                    .prepare(
                        self,
                        position,
                        &old_block,
                        replaced_block_state_id,
                        new_flags,
                    )
                    .await;
                self.block_registry
                    .update_neighbors(self, position, &new_block, new_flags)
                    .await;
                // Slopes also connect to rails diagonally above/below. Only
                // membership changes need this pass, never shape-only writes.
                if old_block.name.ends_with("rail") != new_block.name.ends_with("rail") {
                    for side in BlockDirection::horizontal() {
                        let adjacent = position.offset(side.to_offset());
                        for at in [adjacent.up(), adjacent.down()] {
                            if crate::entity::ai::path::loaded_state(self, at)
                                .await
                                .and_then(Block::from_state_id)
                                .is_some_and(|b| b.name.ends_with("rail"))
                            {
                                Box::pin(self.replace_with_state_for_neighbor_update(
                                    &at,
                                    &side.opposite(),
                                    new_flags,
                                ))
                                .await;
                            }
                        }
                    }
                }
                self.block_registry
                    .prepare(self, position, &new_block, block_state_id, new_flags)
                    .await;
            }
        }
    }

    pub async fn schedule_block_tick(
        &self,
        block: &Block,
        block_pos: BlockPos,
        delay: u16,
        priority: TickPriority,
    ) {
        self.level
            .schedule_block_tick(block.id, block_pos, delay, priority)
            .await;
    }

    pub async fn is_block_tick_scheduled(&self, block_pos: &BlockPos, block: &Block) -> bool {
        self.level
            .is_block_tick_scheduled(block_pos, block.id)
            .await
    }
    // Stream the chunks (don't collect them and then do stuff with them)
    /// Spawns a tokio task to stream chunks.
    /// Important: must be called from an async function (or changed to accept a tokio runtime
    /// handle)
    pub fn receive_chunks(
        &self,
        chunks: Vec<Vector2<i32>>,
    ) -> UnboundedReceiver<(SyncChunk, bool)> {
        let (sender, receiver) = mpsc::unbounded_channel();
        // Put this in another thread so we aren't blocking on it
        let level = self.level.clone();
        self.level.spawn_task(async move {
            let cancel_notifier = level.shutdown_notifier.notified();
            let fetch_task = level.fetch_chunks(&chunks, sender);

            // Don't continue to handle chunks if we are shutting down
            select! {
                () = cancel_notifier => {},
                () = fetch_task => {}
            };
        });

        receiver
    }

    pub async fn receive_chunk(
        &self,
        chunk_pos: Vector2<i32>,
    ) -> Result<(SyncChunk, bool), GetBlockError> {
        self.receive_chunks(vec![chunk_pos])
            .recv()
            .await
            .ok_or(GetBlockError::ChunkUnavailable)
    }

    pub async fn break_block(
        self: &Arc<Self>,
        position: &BlockPos,
        cause: Option<Arc<Player>>,
        flags: BlockFlags,
    ) {
        self.break_if_unchanged(position, cause, flags, None).await;
    }

    pub(crate) async fn break_if_unchanged(
        self: &Arc<Self>,
        position: &BlockPos,
        cause: Option<Arc<Player>>,
        flags: BlockFlags,
        expected: Option<u16>,
    ) -> bool {
        self.break_checked(position, cause, flags, expected, None)
            .await
    }

    pub(crate) async fn break_for_piston(
        self: &Arc<Self>,
        position: &BlockPos,
        flags: BlockFlags,
        expected: u16,
        base: BlockPos,
        piston_state: u16,
    ) -> bool {
        self.break_checked(
            position,
            None,
            flags,
            Some(expected),
            Some((base, piston_state)),
        )
        .await
    }

    async fn break_checked(
        self: &Arc<Self>,
        position: &BlockPos,
        cause: Option<Arc<Player>>,
        flags: BlockFlags,
        expected: Option<u16>,
        piston: Option<(BlockPos, u16)>,
    ) -> bool {
        let Ok((block, state)) = self.get_block_and_block_state(position).await else {
            return false;
        };
        if state.air || expected.is_some_and(|id| id != state.id) {
            return false;
        }
        let tool = match cause.as_ref() {
            Some(player) if !flags.contains(BlockFlags::SKIP_DROPS) => {
                player.inventory.lock().await.held_item().cloned()
            }
            _ => None,
        };
        let mut context = block::DropContext {
            tool,
            player: cause.is_some(),
            projectile: cause.is_none() && expected.is_some() && block.name == "decorated_pot",
            ..Default::default()
        };
        let allowed = !flags.contains(BlockFlags::SKIP_DROPS)
            && self
                .gamerules
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .do_tile_drops;
        let silk_spawner = block.name == "spawner"
            && allowed
            && pumpkin_config::advanced_config()
                .gameplay
                .silk_touch_spawners
            && context.enchantment("silk_touch") > 0;
        let spawner_kind = if silk_spawner {
            self.spawners
                .lock()
                .await
                .get(position)
                .map(|s| s.kind.clone())
        } else {
            None
        };
        let suppress_spawner_xp = block.name == "spawner"
            && (silk_spawner
                || !pumpkin_config::advanced_config()
                    .gameplay
                    .spawner_break_xp_enabled);
        let xp = if allowed && !suppress_spawner_xp {
            context.block_xp(&block)
        } else {
            0
        };
        let event = BlockBreakEvent::new(cause.clone(), block.clone(), xp, allowed);

        let event = crate::plugin::emit(event).await;

        let ice_turns_to_water = block.name == "ice"
            && cause.as_ref().is_some_and(|p| {
                matches!(
                    p.gamemode.load(),
                    pumpkin_util::GameMode::Survival | pumpkin_util::GameMode::Adventure
                )
            })
            && context.enchantment("silk_touch") == 0
            && crate::entity::ai::path::loaded_state(self, position.down())
                .await
                .and_then(pumpkin_world::block::registry::get_state_by_state_id)
                .is_some_and(|below| !below.collision_shapes.is_empty() || below.is_liquid);
        let replacement = if matches!(block.name, "kelp" | "kelp_plant") || ice_turns_to_water {
            Block::WATER.default_state_id
        } else {
            Block::AIR.default_state_id
        };
        if event.cancelled {
            return false;
        }
        // A break listener can remove, rotate or extend the piston while deciding.
        if let Some((base, state)) = piston
            && crate::entity::ai::path::loaded_state(self, base).await != Some(state)
        {
            return false;
        }
        let (_, changed, paired) = self
            .write_block_state(
                position,
                replacement,
                flags,
                Some(state.id),
                None,
                (allowed && event.drop).then_some(&mut context),
            )
            .await;
        if changed {
            context.matching_half = Some(paired);
            let broken_block_state_id = state.id;

            let particles_packet = CWorldEvent::new(
                WorldEvent::BlockBroken as i32,
                *position,
                broken_block_state_id.into(),
                false,
            );

            let do_tile_drops = self
                .gamerules
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .do_tile_drops;
            if allowed && do_tile_drops {
                if event.drop {
                    if silk_spawner {
                        let mut stack = pumpkin_world::item::ItemStack::new(
                            1,
                            pumpkin_data::item::Item::SPAWNER,
                        );
                        if let Some(kind) = spawner_kind {
                            stack.patch.added.push((
                                6,
                                crate::net::menus::plain_text(&format!("{kind} Spawner")),
                            ));
                        }
                        block::drop_stack(self, position, stack).await;
                    } else {
                        block::drop_with_context(
                            self,
                            &block,
                            position,
                            false,
                            broken_block_state_id,
                            context,
                        )
                        .await;
                    }
                }
                if event.exp > 0 {
                    crate::entity::experience_orb::ExperienceOrbEntity::spawn(
                        self,
                        position.to_f64(),
                        event.exp,
                    )
                    .await;
                }
            }

            match cause {
                Some(player) => {
                    self.broadcast_packet_except(&[player.gameprofile.id], &particles_packet)
                        .await;
                }
                None => self.broadcast_packet_all(&particles_packet).await,
            }
            return true;
        }
        false
    }

    pub async fn get_chunk(&self, position: &BlockPos) -> Result<SyncChunk, GetBlockError> {
        let (coord, _) = position.chunk_and_chunk_relative_position();
        if let Some(chunk) = self.level.try_get_chunk(coord) {
            return Ok(chunk.clone());
        }
        if crate::block::storage::HOPPER_READ
            .try_with(|active| *active)
            .unwrap_or(false)
        {
            return Err(GetBlockError::ChunkUnavailable);
        }
        Ok(self.receive_chunk(coord).await?.0)
    }

    pub async fn get_block_state_id(&self, position: &BlockPos) -> Result<u16, GetBlockError> {
        if !self.valid_height(position.0.y) {
            return Err(GetBlockError::BlockOutOfWorldBounds);
        }
        let chunk = self.get_chunk(position).await?;
        let (_, relative) = position.chunk_and_chunk_relative_position();
        let relative = ChunkRelativeBlockCoordinates::from(relative);

        let chunk: tokio::sync::RwLockReadGuard<ChunkData> = chunk.read().await;

        let Some(id) = chunk.blocks.get_block(relative) else {
            return Err(GetBlockError::BlockOutOfWorldBounds);
        };

        Ok(id)
    }

    /// Gets a `Block` from the block registry. Returns `None` if the block was not found.
    pub async fn get_block(
        &self,
        position: &BlockPos,
    ) -> Result<pumpkin_data::block::Block, GetBlockError> {
        let id = self.get_block_state_id(position).await?;
        get_block_by_state_id(id).ok_or(GetBlockError::InvalidBlockId)
    }

    /// Gets the `BlockState` from the block registry. Returns `None` if the block state was not found.
    pub async fn get_block_state(
        &self,
        position: &BlockPos,
    ) -> Result<pumpkin_data::block::BlockState, GetBlockError> {
        let id = self.get_block_state_id(position).await?;
        get_state_by_state_id(id).ok_or(GetBlockError::InvalidBlockId)
    }

    pub fn get_state_by_id(
        &self,
        id: u16,
    ) -> Result<pumpkin_data::block::BlockState, GetBlockError> {
        get_state_by_state_id(id).ok_or(GetBlockError::InvalidBlockId)
    }

    /// Gets the Block + Block state from the Block Registry, Returns None if the Block state has not been found
    pub async fn get_block_and_block_state(
        &self,
        position: &BlockPos,
    ) -> Result<(pumpkin_data::block::Block, pumpkin_data::block::BlockState), GetBlockError> {
        let id = self.get_block_state_id(position).await?;
        get_block_and_state_by_state_id(id).ok_or(GetBlockError::InvalidBlockId)
    }

    /// Updates neighboring blocks of a block
    pub async fn update_neighbors(
        self: &Arc<Self>,
        block_pos: &BlockPos,
        except: Option<&BlockDirection>,
    ) {
        let Ok(source_block) = self.get_block(block_pos).await else {
            return;
        };
        for direction in BlockDirection::update_order() {
            if Some(&direction) == except {
                continue;
            }
            let neighbor_pos = block_pos.offset(direction.to_offset());
            let neighbor_block = self.get_block(&neighbor_pos).await;
            if let Ok(neighbor_block) = neighbor_block {
                if let Some(neighbor_pumpkin_block) =
                    self.block_registry.get_pumpkin_block(&neighbor_block)
                {
                    neighbor_pumpkin_block
                        .on_neighbor_update(
                            self,
                            &neighbor_block,
                            &neighbor_pos,
                            &source_block,
                            false,
                        )
                        .await;
                }
            }
        }
    }

    pub async fn update_neighbor(
        self: &Arc<Self>,
        neighbor_block_pos: &BlockPos,
        source_block: &Block,
    ) {
        let Ok(neighbor_block) = self.get_block(neighbor_block_pos).await else {
            return;
        };

        if neighbor_block.id == Block::NETHER_PORTAL.id {
            Box::pin(self.validate_portal(*neighbor_block_pos)).await;
            return;
        }
        if let Some(neighbor_pumpkin_block) = self.block_registry.get_pumpkin_block(&neighbor_block)
        {
            neighbor_pumpkin_block
                .on_neighbor_update(
                    self,
                    &neighbor_block,
                    neighbor_block_pos,
                    source_block,
                    false,
                )
                .await;
        }
    }

    pub async fn replace_with_state_for_neighbor_update(
        self: &Arc<Self>,
        block_pos: &BlockPos,
        direction: &BlockDirection,
        flags: BlockFlags,
    ) {
        let (block, block_state) = match self.get_block_and_block_state(block_pos).await {
            Ok(block) => block,
            Err(_error) => {
                // Neighbor is outside the world. Don't try to update it
                return;
            }
        };

        if flags.contains(BlockFlags::SKIP_REDSTONE_WIRE_STATE_REPLACEMENT)
            && block.id == Block::REDSTONE_WIRE.id
        {
            return;
        }

        let neighbor_pos = block_pos.offset(direction.to_offset());
        let Ok(neighbor_state_id) = self.get_block_state_id(&neighbor_pos).await else {
            return;
        };

        let new_state_id = self
            .block_registry
            .get_state_for_neighbor_update(
                self,
                &block,
                block_state.id,
                block_pos,
                direction,
                &neighbor_pos,
                neighbor_state_id,
            )
            .await;

        if new_state_id != block_state.id {
            self.replace_block_state(block_pos, block_state.id, new_state_id, flags)
                .await;
        }
    }
}
