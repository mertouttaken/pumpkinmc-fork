use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
    sync::Arc,
};

use dashmap::{DashMap, Entry};
use num_traits::Zero;
use pumpkin_config::{advanced_config, chunk::ChunkFormat};
use pumpkin_util::math::{position::BlockPos, vector2::Vector2};
use tokio::{
    sync::{Mutex, Notify, RwLock, mpsc},
    task::{JoinHandle, JoinSet},
};
use tokio_util::task::TaskTracker;

use crate::{
    chunk::{
        ChunkData, ChunkParsingError, ChunkReadingError, ScheduledTick, TickPriority,
        format::{anvil::AnvilChunkFile, linear::LinearFile},
        io::{ChunkIO, LoadedData, chunk_file_manager::ChunkFileManager},
    },
    generation::{Seed, WorldGenerator, configured_generator},
    lock::{LevelLocker, anvil::AnvilLevelLocker},
    world_info::{
        LevelData, WorldInfoError, WorldInfoReader, WorldInfoWriter,
        anvil::{AnvilLevelInfo, LEVEL_DAT_BACKUP_FILE_NAME, LEVEL_DAT_FILE_NAME},
    },
};

mod block_ticks;
use block_ticks::BlockTicks;

pub type SyncChunk = Arc<RwLock<ChunkData>>;

// An unreadable chunk may contain player builds. Only regenerate known gaps.
fn can_generate_after_error(error: &ChunkReadingError) -> bool {
    matches!(
        error,
        ChunkReadingError::ChunkNotExist
            | ChunkReadingError::ParsingError(ChunkParsingError::ChunkNotGenerated)
    )
}

#[test]
fn generation_requires_a_missing_or_unfinished_chunk() {
    use ChunkReadingError::*;
    assert!(can_generate_after_error(&ChunkNotExist));
    assert!(can_generate_after_error(&ParsingError(
        ChunkParsingError::ChunkNotGenerated
    )));
    for err in [
        InvalidHeader,
        RegionIsInvalid,
        IoError(std::io::ErrorKind::PermissionDenied),
        ParsingError(ChunkParsingError::ErrorDeserializingChunk(
            "unreadable".into(),
        )),
        Compression(crate::chunk::CompressionError::UnknownCompression),
    ] {
        assert!(!can_generate_after_error(&err));
    }
}

/// The `Level` module provides functionality for working with chunks within or outside a Minecraft world.
///
/// Key features include:
///
/// - **Chunk Loading:** Efficiently loads chunks from disk.
/// - **Chunk Caching:** Stores accessed chunks in memory for faster access.
/// - **Chunk Generation:** Generates new chunks on-demand using a specified `WorldGenerator`.
///
/// For more details on world generation, refer to the `WorldGenerator` module.
pub struct Level {
    pub seed: Seed,
    pub level_info: LevelData,
    /// Set only after recovery when there was no level.dat to load.
    pub needs_initial_spawn: bool,
    world_info_writer: Arc<dyn WorldInfoWriter>,
    level_folder: LevelFolder,

    // Holds this level's spawn chunks, which are always loaded
    spawn_chunks: Arc<DashMap<Vector2<i32>, SyncChunk>>,

    // Chunks that are paired with chunk watchers. When a chunk is no longer watched, it is removed
    // from the loaded chunks map and sent to the underlying ChunkIO
    pub loaded_chunks: Arc<DashMap<Vector2<i32>, SyncChunk>>,
    // Coalesce membership changes until the world flushes border lighting.
    light_changes: Arc<std::sync::Mutex<HashSet<Vector2<i32>>>>,
    chunk_watchers: Arc<DashMap<Vector2<i32>, usize>>,

    chunk_saver: Arc<dyn ChunkIO<Data = SyncChunk>>,
    world_gen: Arc<dyn WorldGenerator>,
    // Gets unlocked when dropped
    // TODO: Make this a trait
    _locker: Arc<AnvilLevelLocker>,
    block_ticks: Arc<Mutex<BlockTicks>>,
    has_block_ticks: Arc<std::sync::atomic::AtomicBool>,
    chunk_save: Mutex<()>,
    /// Tracks tasks associated with this world instance
    tasks: TaskTracker,
    /// Notification that interrupts tasks for shutdown
    pub shutdown_notifier: Notify,
}

#[derive(Clone)]
pub struct LevelFolder {
    pub root_folder: PathBuf,
    pub region_folder: PathBuf,
}

impl Level {
    pub fn root(&self) -> &std::path::Path {
        &self.level_folder.root_folder
    }
    pub fn set_realm(&mut self, seed: u64, end: bool) {
        self.seed = Seed(seed);
        self.level_info.world_gen_settings.seed = seed as i64;
        self.world_gen = Arc::new(crate::generation::Realm { seed, end });
    }

    pub fn locate(&self, name: &str, origin: Vector2<i32>) -> Option<[i32; 3]> {
        self.world_gen.locate(name, origin)
    }
    pub fn from_root_folder(root_folder: PathBuf) -> Self {
        // If we are using an already existing world we want to read the seed from the level.dat, If not we want to check if there is a seed in the config, if not lets create a random one
        let region_folder = root_folder.join("region");
        if !region_folder.exists() {
            std::fs::create_dir_all(&region_folder).expect("Failed to create Region folder");
        }
        let level_folder = LevelFolder {
            root_folder,
            region_folder,
        };

        // if we fail to lock, lets crash ???. maybe not the best solution when we have a large server with many worlds and one is locked.
        // So TODO
        let locker = AnvilLevelLocker::look(&level_folder).expect("Failed to lock level");

        crate::data::checkpoint::recover(&level_folder.root_folder)
            .expect("Cannot recover committed world checkpoint safely");
        // TODO: Load info correctly based on world format type
        let level_info = AnvilLevelInfo.read_world_info(&level_folder);
        if let Err(error) = &level_info {
            match error {
                // If it doesn't exist, just make a new one
                WorldInfoError::InfoNotFound => (),
                WorldInfoError::UnsupportedVersion(version) => {
                    log::error!("Failed to load world info!, {version}");
                    log::error!("{}", error);
                    panic!("Unsupported world data! See the logs for more info.");
                }
                e => {
                    panic!("World Error {}", e);
                }
            }
        } else {
            let dat_path = level_folder.root_folder.join(LEVEL_DAT_FILE_NAME);
            if dat_path.exists() {
                let backup_path = level_folder.root_folder.join(LEVEL_DAT_BACKUP_FILE_NAME);
                fs::copy(dat_path, backup_path).unwrap();
            }
        }

        let needs_initial_spawn = level_info.is_err();
        let level_info = level_info.unwrap_or_default(); // TODO: Improve error handling
        log::info!(
            "Loading world with seed: {}",
            level_info.world_gen_settings.seed
        );

        let seed = Seed(level_info.world_gen_settings.seed as u64);
        let world_gen = configured_generator(seed).into();

        let chunk_saver: Arc<dyn ChunkIO<Data = SyncChunk>> = match advanced_config().chunk.format {
            //ChunkFormat::Anvil => (Arc::new(AnvilChunkFormat), Arc::new(AnvilChunkFormat)),
            ChunkFormat::Linear => Arc::new(ChunkFileManager::<LinearFile>::default()),
            ChunkFormat::Anvil => Arc::new(ChunkFileManager::<AnvilChunkFile>::default()),
        };

        Self {
            seed,
            world_gen,
            world_info_writer: Arc::new(AnvilLevelInfo),
            level_folder,
            chunk_saver,
            spawn_chunks: Arc::new(DashMap::new()),
            loaded_chunks: Arc::new(DashMap::new()),
            light_changes: Default::default(),
            chunk_watchers: Arc::new(DashMap::new()),
            level_info,
            needs_initial_spawn,
            _locker: Arc::new(locker),
            tasks: TaskTracker::new(),
            shutdown_notifier: Notify::new(),
            block_ticks: Arc::new(Mutex::new(BlockTicks::default())),
            has_block_ticks: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            chunk_save: Mutex::new(()),
        }
    }

    /// Spawns a task associated with this world. All tasks spawned with this method are awaited
    /// when the client. This means tasks should complete in a reasonable (no looping) amount of time.
    pub fn spawn_task<F>(&self, task: F) -> JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.tasks.spawn(task)
    }

    pub async fn shutdown(&self) {
        self.shutdown_with_info(self.level_info.clone()).await;
    }

    /// Flush watched and unwatched regions without evicting active chunks.
    /// Keep unload writes excluded until the manifest has been published.
    pub async fn checkpoint(&self, info: LevelData) -> std::io::Result<()> {
        let _save = self.chunk_save.lock().await;
        let chunks = self
            .loaded_chunks
            .iter()
            .map(|e| (*e.key(), e.value().clone()))
            .collect();
        if !self.persist_chunks(chunks, false).await {
            return Err(std::io::Error::other("Incomplete chunk snapshot"));
        }
        self.chunk_saver
            .flush_cached_regions()
            .await
            .map_err(std::io::Error::other)?;
        self.world_info_writer
            .write_world_info(info, &self.level_folder)
            .map_err(std::io::Error::other)?;
        let root = self.level_folder.root_folder.clone();
        tokio::task::spawn_blocking(move || crate::data::checkpoint::commit(&root))
            .await
            .map_err(std::io::Error::other)?
    }

    pub async fn shutdown_with_info(&self, info: LevelData) -> bool {
        log::info!("Saving level...");

        self.shutdown_notifier.notify_waiters();
        self.tasks.close();
        log::debug!("Awaiting level tasks");
        self.tasks.wait().await;
        log::debug!("Done awaiting level tasks");

        // wait for chunks currently saving in other threads
        self.chunk_saver.block_and_await_ongoing_tasks().await;

        // save all chunks currently in memory
        let chunks_to_write = self
            .loaded_chunks
            .iter()
            .map(|chunk| (*chunk.key(), chunk.value().clone()))
            .collect::<Vec<_>>();

        // TODO: I think the chunk_saver should be at the server level
        self.chunk_saver.clear_watched_chunks().await;
        if !self.write_chunks(chunks_to_write).await {
            log::error!("Chunk save failed. Retaining loaded chunks and previous level.dat");
            return false;
        }
        if let Err(err) = self.chunk_saver.flush_cached_regions().await {
            log::error!("Deferred region save failed: {err}. Retaining previous level.dat");
            return false;
        }
        self.loaded_chunks.clear();

        // then lets save the world info
        let result = self
            .world_info_writer
            .write_world_info(info, &self.level_folder);

        if let Err(err) = result {
            log::error!("Failed to save level.dat: {}", err);
            return false;
        }
        true
    }

    pub fn take_light_changes(&self) -> HashSet<Vector2<i32>> {
        std::mem::take(&mut *self.light_changes.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn loaded_chunk_count(&self) -> usize {
        self.loaded_chunks.len()
    }

    pub async fn clean_up_log(&self) {
        self.chunk_saver.clean_up_log().await;
    }

    pub fn list_cached(&self) {
        for entry in self.loaded_chunks.iter() {
            log::debug!("In map: {:?}", entry.key());
        }
    }

    /// Marks chunks as "watched" by a unique player. When no players are watching a chunk,
    /// it is removed from memory. Should only be called on chunks the player was not watching
    /// before
    pub async fn mark_chunks_as_newly_watched(&self, chunks: &[Vector2<i32>]) {
        for chunk in chunks {
            log::trace!("{:?} marked as newly watched", chunk);
            match self.chunk_watchers.entry(*chunk) {
                Entry::Occupied(mut occupied) => {
                    let value = occupied.get_mut();
                    if let Some(new_value) = value.checked_add(1) {
                        *value = new_value;
                        //log::debug!("Watch value for {:?}: {}", chunk, value);
                    } else {
                        log::error!("Watching overflow on chunk {:?}", chunk);
                    }
                }
                Entry::Vacant(vacant) => {
                    vacant.insert(1);
                }
            }
        }

        self.chunk_saver
            .watch_chunks(&self.level_folder, chunks)
            .await;
    }

    #[inline]
    pub async fn mark_chunk_as_newly_watched(&self, chunk: Vector2<i32>) {
        self.mark_chunks_as_newly_watched(&[chunk]).await;
    }

    /// Marks chunks no longer "watched" by a unique player. When no players are watching a chunk,
    /// it is removed from memory. Should only be called on chunks the player was watching before
    pub async fn mark_chunks_as_not_watched(&self, chunks: &[Vector2<i32>]) -> Vec<Vector2<i32>> {
        let mut chunks_to_clean = Vec::new();

        for chunk in chunks {
            log::trace!("{:?} marked as no longer watched", chunk);
            match self.chunk_watchers.entry(*chunk) {
                Entry::Occupied(mut occupied) => {
                    let value = occupied.get_mut();
                    *value = value.saturating_sub(1);

                    if *value == 0 {
                        occupied.remove_entry();
                        chunks_to_clean.push(*chunk);
                    }
                }
                Entry::Vacant(_) => {
                    // This can be:
                    // - Player disconnecting before all packets have been sent
                    // - Player moving so fast that the chunk leaves the render distance before it
                    // is loaded into memory
                }
            }
        }

        self.chunk_saver
            .unwatch_chunks(&self.level_folder, chunks)
            .await;
        chunks_to_clean
    }

    /// Returns whether the chunk should be removed from memory
    #[inline]
    pub async fn mark_chunk_as_not_watched(&self, chunk: Vector2<i32>) -> bool {
        !self.mark_chunks_as_not_watched(&[chunk]).await.is_empty()
    }

    pub async fn clean_chunks(self: &Arc<Self>, chunks: &[Vector2<i32>]) {
        // Care needs to be take here because of interweaving case:
        // 1) Remove chunk from cache
        // 2) Another player wants same chunk
        // 3) Load (old) chunk from serializer
        // 4) Write (new) chunk from serializer
        // Now outdated chunk data is cached and will be written later

        let chunks_with_no_watchers = chunks
            .iter()
            .filter_map(|pos| {
                // Only chunks that have no entry in the watcher map or have 0 watchers
                if self
                    .chunk_watchers
                    .get(pos)
                    .is_none_or(|count| count.is_zero())
                {
                    self.loaded_chunks
                        .get(pos)
                        .map(|chunk| (*pos, chunk.value().clone()))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();

        let level = self.clone();
        self.spawn_task(async move {
            let _save = level.chunk_save.lock().await;
            // Queued unloads may refer to a previous instance of this chunk.
            let pending = chunks_with_no_watchers
                .into_iter()
                .filter(|(pos, chunk)| {
                    !level.is_chunk_watched(pos)
                        && level
                            .loaded_chunks
                            .get(pos)
                            .is_some_and(|current| Arc::ptr_eq(current.value(), chunk))
                })
                .collect();
            level.persist_chunks(pending, true).await;
        });
    }

    pub async fn clean_chunk(self: &Arc<Self>, chunk: &Vector2<i32>) {
        self.clean_chunks(&[*chunk]).await;
    }

    pub fn is_chunk_watched(&self, chunk: &Vector2<i32>) -> bool {
        self.chunk_watchers
            .get(chunk)
            .is_some_and(|count| !count.is_zero())
    }

    pub fn clean_memory(&self) {
        self.chunk_watchers.retain(|_, watcher| !watcher.is_zero());
        // Only persist_chunks may evict data after a successful save.

        // if the difference is too big, we can shrink the loaded chunks
        // (1024 chunks is the equivalent to a 32x32 chunks area)
        if self.chunk_watchers.capacity() - self.chunk_watchers.len() >= 4096 {
            self.chunk_watchers.shrink_to_fit();
        }

        // if the difference is too big, we can shrink the loaded chunks
        // (1024 chunks is the equivalent to a 32x32 chunks area)
        if self.loaded_chunks.capacity() - self.loaded_chunks.len() >= 4096 {
            self.loaded_chunks.shrink_to_fit();
        }
    }

    pub async fn write_chunks(&self, chunks: Vec<(Vector2<i32>, SyncChunk)>) -> bool {
        let _save = self.chunk_save.lock().await;
        self.persist_chunks(chunks, false).await
    }

    async fn persist_chunks(&self, chunks: Vec<(Vector2<i32>, SyncChunk)>, unload: bool) -> bool {
        if chunks.is_empty() {
            return true;
        }
        // Keep deadlines visible to cancellation and deduplication during disk I/O.
        // Snapshot only the requested chunks, preserving insertion order on disk.
        let mut snapshot = HashMap::new();
        if self
            .has_block_ticks
            .load(std::sync::atomic::Ordering::Acquire)
        {
            let ticks = self.block_ticks.lock().await;
            if !ticks.is_empty() {
                for (coord, _) in &chunks {
                    let pending = ticks.snapshot(coord);
                    if !pending.is_empty() {
                        snapshot.insert(*coord, pending);
                    }
                }
            }
        }
        let mut dirty_chunks = Vec::new();
        for (coord, chunk) in &chunks {
            let pending = snapshot.remove(coord);
            let (unchanged, is_dirty) = {
                let data = chunk.read().await;
                let unchanged = match &pending {
                    Some(pending) => data.block_ticks == *pending,
                    None => data.block_ticks.is_empty(),
                };
                (unchanged, data.dirty)
            };
            if !unchanged {
                let mut data = chunk.write().await;
                data.block_ticks = pending.unwrap_or_default();
                data.dirty = true;
                if !unload {
                    dirty_chunks.push((*coord, chunk.clone()));
                }
            } else if !unload && is_dirty {
                dirty_chunks.push((*coord, chunk.clone()));
            }
        }
        drop(snapshot);

        if !unload {
            if dirty_chunks.is_empty() {
                return true;
            }
            let result = self
                .chunk_saver
                .save_chunks(&self.level_folder, dirty_chunks.clone())
                .await;
            if let Err(error) = &result {
                log::error!("Chunk save failed, retaining batch for retry: {error}");
                for (_, chunk) in dirty_chunks {
                    chunk.write().await.dirty = true;
                }
                return false;
            }
            return true;
        }

        let result = self
            .chunk_saver
            .save_chunks(&self.level_folder, chunks.clone())
            .await;
        if let Err(error) = &result {
            log::error!("Chunk save failed, retaining batch for retry: {error}");
        }
        let mut ticks = self.block_ticks.lock().await;
        let mut evicted = HashSet::new();
        for (pos, chunk) in chunks {
            let mut data = chunk.write().await;
            // New, cancelled, or advanced ticks require a fresh save before eviction.
            if result.is_err() || ticks.snapshot(&pos) != data.block_ticks {
                data.dirty = true;
                continue;
            }
            if !data.dirty
                && self
                    .loaded_chunks
                    .remove_if(&pos, |_, current| {
                        Arc::ptr_eq(current, &chunk) && !self.is_chunk_watched(&pos)
                    })
                    .is_some()
            {
                evicted.insert(pos);
            }
        }
        if !evicted.is_empty() {
            self.light_changes
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .extend(evicted.iter().copied());
            for coord in &evicted {
                ticks.evict(coord);
            }
            self.has_block_ticks
                .store(!ticks.is_empty(), std::sync::atomic::Ordering::Release);
        }
        result.is_ok()
    }

    /// Initializes the spawn chunks to these chunks
    pub async fn read_spawn_chunks(self: &Arc<Self>, chunks: &[Vector2<i32>]) {
        let keep: std::collections::HashSet<_> = chunks.iter().copied().collect();
        self.spawn_chunks.retain(|pos, _| keep.contains(pos));
        if chunks.is_empty() {
            return;
        }
        let (send, mut recv) = mpsc::unbounded_channel();

        let fetcher = self.fetch_chunks(chunks, send);
        let handler = async {
            while let Some((chunk, _)) = recv.recv().await {
                let pos = chunk.read().await.position;
                self.spawn_chunks.insert(pos, chunk);
            }
        };

        let _ = tokio::join!(fetcher, handler);
        log::debug!("Read {} chunks as spawn chunks", chunks.len());
    }

    /// Reads/Generates many chunks in a world
    /// Note: The order of the output chunks will almost never be in the same order as the order of input chunks
    pub async fn fetch_chunks(
        self: &Arc<Self>,
        chunks: &[Vector2<i32>],
        channel: mpsc::UnboundedSender<(SyncChunk, bool)>,
    ) {
        if chunks.is_empty() {
            return;
        }

        // A player can leave while reads or generation are still in flight.
        // Drain the internal bridges so producers are never left blocked.
        let send_chunk =
            |is_new: bool, chunk: SyncChunk, channel: &mpsc::UnboundedSender<(SyncChunk, bool)>| {
                let _ = channel.send((chunk, is_new));
            };

        // First send all chunks that we have cached
        // We expect best case scenario to have all cached
        let mut remaining_chunks = Vec::new();
        for chunk in chunks {
            if channel.is_closed() {
                return;
            }
            if let Some(chunk) = self.loaded_chunks.get(chunk) {
                send_chunk(false, chunk.value().clone(), &channel);
            } else if let Some(spawn_chunk) = self.spawn_chunks.get(chunk) {
                let arc = spawn_chunk.value().clone();
                let pending = arc.read().await.block_ticks.clone();
                let value = if pending.is_empty() {
                    match self.loaded_chunks.entry(*chunk) {
                        Entry::Occupied(entry) => entry.get().clone(),
                        Entry::Vacant(entry) => {
                            self.light_changes
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .insert(*chunk);
                            entry.insert(arc).value().clone()
                        }
                    }
                } else {
                    let mut ticks = self.block_ticks.lock().await;
                    match self.loaded_chunks.entry(*chunk) {
                        Entry::Occupied(entry) => entry.get().clone(),
                        Entry::Vacant(entry) => {
                            self.light_changes
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .insert(*chunk);
                            for tick in pending {
                                ticks.push(tick);
                            }
                            self.has_block_ticks
                                .store(true, std::sync::atomic::Ordering::Release);
                            entry.insert(arc).value().clone()
                        }
                    }
                };
                send_chunk(false, value, &channel);
            } else {
                remaining_chunks.push(*chunk);
            }
        }

        if remaining_chunks.is_empty() {
            return;
        }

        // These just pass data between async tasks, each of which do not block on anything, so
        // these do not need to hold a lot
        let (load_bridge_send, mut load_bridge_recv) =
            tokio::sync::mpsc::channel::<LoadedData<SyncChunk, ChunkReadingError>>(16);
        let (generate_bridge_send, mut generate_bridge_recv) = tokio::sync::mpsc::channel(16);

        let load_channel = channel.clone();
        let loaded_chunks = self.loaded_chunks.clone();
        let level_block_ticks = self.block_ticks.clone();
        let level_has_block_ticks = self.has_block_ticks.clone();
        let changes = self.light_changes.clone();
        let handle_load = async move {
            while let Some(data) = load_bridge_recv.recv().await {
                if load_channel.is_closed() {
                    continue;
                }
                match data {
                    LoadedData::Loaded(chunk) => {
                        let (position, block_ticks) = {
                            let guard = chunk.read().await;
                            (guard.position, guard.block_ticks.clone())
                        };
                        let value = if block_ticks.is_empty() {
                            match loaded_chunks.entry(position) {
                                Entry::Occupied(entry) => entry.get().clone(),
                                Entry::Vacant(entry) => {
                                    changes
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .insert(position);
                                    entry.insert(chunk).value().clone()
                                }
                            }
                        } else {
                            let mut ticks = level_block_ticks.lock().await;
                            match loaded_chunks.entry(position) {
                                Entry::Occupied(entry) => entry.get().clone(),
                                Entry::Vacant(entry) => {
                                    changes
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .insert(position);
                                    for tick in block_ticks {
                                        ticks.push(tick);
                                    }
                                    level_has_block_ticks
                                        .store(true, std::sync::atomic::Ordering::Release);
                                    entry.insert(chunk).value().clone()
                                }
                            }
                        };
                        send_chunk(false, value, &load_channel);
                    }
                    LoadedData::Missing(pos) => generate_bridge_send
                        .send(pos)
                        .await
                        .expect("Failed to send position to generation handler"),
                    LoadedData::Error((pos, error)) => {
                        if !can_generate_after_error(&error) {
                            log::error!(
                                "Chunk {pos:?} could not be read: {error}. Leaving its disk data untouched."
                            );
                            continue;
                        }
                        generate_bridge_send
                            .send(pos)
                            .await
                            .expect("Failed to send position to generation handler");
                    }
                }
            }
        };

        let loaded_chunks = self.loaded_chunks.clone();
        let world_gen = self.world_gen.clone();
        let changes = self.light_changes.clone();
        let handle_generate = async move {
            while let Some(pos) = generate_bridge_recv.recv().await {
                if channel.is_closed() {
                    continue;
                }
                let loaded_chunks = loaded_chunks.clone();
                let changes = changes.clone();
                let world_gen = world_gen.clone();
                let channel = channel.clone();
                rayon::spawn(move || {
                    if channel.is_closed() {
                        return;
                    }
                    let result = loaded_chunks
                        .entry(pos)
                        .or_insert_with(|| {
                            // Avoid possible duplicating work by doing this within the dashmap lock
                            let generated_chunk = world_gen.generate_chunk(pos);
                            changes
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .insert(pos);
                            Arc::new(RwLock::new(generated_chunk))
                        })
                        .value()
                        .clone();

                    send_chunk(true, result, &channel);
                });
            }
        };

        let mut set = JoinSet::new();
        set.spawn(handle_load);
        set.spawn(handle_generate);

        self.chunk_saver
            .fetch_chunks(&self.level_folder, &remaining_chunks, load_bridge_send)
            .await;
        let _ = set.join_all().await;
    }

    pub fn try_get_chunk(
        &self,
        coordinates: Vector2<i32>,
    ) -> Option<dashmap::mapref::one::Ref<'_, Vector2<i32>, Arc<RwLock<ChunkData>>>> {
        self.loaded_chunks.try_get(&coordinates).try_unwrap()
    }

    pub async fn get_and_tick_block_ticks(&self) -> Vec<ScheduledTick> {
        if !self
            .has_block_ticks
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return Vec::new();
        }
        let mut block_ticks = self.block_ticks.lock().await;
        let ready = block_ticks.advance();
        if block_ticks.is_empty() {
            self.has_block_ticks
                .store(false, std::sync::atomic::Ordering::Release);
        }
        ready
    }

    pub async fn is_block_tick_scheduled(&self, block_pos: &BlockPos, block_id: u16) -> bool {
        if !self
            .has_block_ticks
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return false;
        }
        self.block_ticks.lock().await.contains(*block_pos, block_id)
    }

    /// Keep the first due time across repeated neighbor updates. Passing None cancels it.
    pub async fn set_unique_block_tick(
        &self,
        block_id: u16,
        block_pos: BlockPos,
        delay: Option<u16>,
        priority: TickPriority,
    ) {
        if delay.is_none()
            && !self
                .has_block_ticks
                .load(std::sync::atomic::Ordering::Acquire)
        {
            return;
        }
        let mut ticks = self.block_ticks.lock().await;
        ticks.set_unique(block_id, block_pos, delay, priority);
        self.has_block_ticks
            .store(!ticks.is_empty(), std::sync::atomic::Ordering::Release);
    }

    pub async fn schedule_block_tick(
        &self,
        block_id: u16,
        block_pos: BlockPos,
        delay: u16,
        priority: TickPriority,
    ) {
        let mut block_ticks = self.block_ticks.lock().await;
        block_ticks.push(ScheduledTick {
            block_pos,
            delay,
            priority,
            target_block_id: block_id,
        });
        self.has_block_ticks
            .store(true, std::sync::atomic::Ordering::Release);
    }
}
