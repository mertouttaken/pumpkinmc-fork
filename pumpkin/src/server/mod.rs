use crate::block::registry::BlockRegistry;
use crate::command::commands::default_dispatcher;
use crate::command::commands::defaultgamemode::DefaultGamemode;
use crate::data::player_server_data::ServerPlayerData;
use crate::entity::EntityId;
use crate::item::registry::ItemRegistry;
use crate::net::EncryptionError;
use crate::plugin::player::player_login::PlayerLoginEvent;
use crate::plugin::server::server_broadcast::ServerBroadcastEvent;
use crate::world::custom_bossbar::CustomBossbars;
use crate::{
    command::dispatcher::CommandDispatcher, entity::player::Player, net::Client, world::World,
};
use bytes::Bytes;
use connection_cache::{CachedBranding, CachedStatus};
use key_store::KeyStore;
use pumpkin_config::{BASIC_CONFIG, advanced_config};
use pumpkin_data::block::Block;
use pumpkin_inventory::Container;
use pumpkin_inventory::drag_handler::DragHandler;
use pumpkin_macros::send_cancellable;
use pumpkin_protocol::client::login::CEncryptionRequest;
use pumpkin_protocol::{ClientPacket, client::config::CPluginMessage};
use pumpkin_registry::{DimensionType, Registry};
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector2::Vector2;
use pumpkin_util::text::TextComponent;
use pumpkin_world::dimension::Dimension;
use rand::prelude::SliceRandom;
use std::net::IpAddr;
use std::sync::atomic::AtomicU32;
use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};
use tokio::sync::{Mutex, RwLock};
use tokio::task::JoinHandle;
use tokio_util::task::TaskTracker;

mod connection_cache;
pub(crate) mod furnaces;
mod key_store;
pub mod ticker;
pub(crate) mod timings;

pub const CURRENT_MC_VERSION: &str = "1.21.4";

/// Represents a Minecraft server instance.
pub struct Server {
    /// Handles cryptographic keys for secure communication.
    key_store: KeyStore,
    /// Manages server status information.
    server_listing: Mutex<CachedStatus>,
    /// Saves server branding information.
    server_branding: CachedBranding,
    /// Saves and dispatches commands to appropriate handlers.
    pub command_dispatcher: RwLock<CommandDispatcher>,
    /// Block behaviour.
    pub block_registry: Arc<BlockRegistry>,
    /// Item behaviour.
    pub item_registry: Arc<ItemRegistry>,
    /// Manages multiple worlds within the server.
    pub worlds: RwLock<Vec<Arc<World>>>,
    /// Packet mutations and player lifecycle operations share the read side.
    pub(crate) checkpoint_gate: RwLock<()>,
    // All the dimensions that exist on the server.
    pub dimensions: Vec<DimensionType>,
    /// Caches game registries for efficient access.
    pub cached_registry: Vec<Registry>,
    /// Tracks open containers used for item interactions.
    // TODO: should have per player open_containers
    pub open_containers: Arc<RwLock<crate::world::ContainerRegistry>>,
    pub drag_handler: DragHandler,
    /// Assigns unique IDs to containers.
    container_id: Arc<AtomicU32>,
    /// Manages authentication with an authentication server, if enabled.
    pub auth_client: Option<reqwest::Client>,
    /// Cached Mojang public keys used to verify player chat certificates.
    pub(crate) mojang_keys: crate::net::chat::MojangKeyCache,
    /// The server's custom bossbars
    pub bossbars: Mutex<CustomBossbars>,
    /// The default gamemode when a player joins the server (reset every restart)
    pub defaultgamemode: Mutex<DefaultGamemode>,
    /// Manages player data storage
    pub player_data_storage: ServerPlayerData,
    pub(crate) tick_metrics: std::sync::Mutex<ticker::TickMetrics>,
    pub(crate) tick_control: std::sync::Mutex<ticker::TickControl>,
    pub(crate) timings: timings::TimingsProfiler,
    /// Accounts currently mid-join to prevent concurrent duplicate logins from racing on playerdata or world insertion.
    pending_logins: std::sync::Mutex<Vec<(uuid::Uuid, String)>>,
    tasks: TaskTracker,
}

struct PendingLoginGuard<'a> {
    pending: &'a std::sync::Mutex<Vec<(uuid::Uuid, String)>>,
    uuid: uuid::Uuid,
    lower_name: String,
}

impl Drop for PendingLoginGuard<'_> {
    fn drop(&mut self) {
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(idx) = pending
            .iter()
            .position(|(u, n)| *u == self.uuid && *n == self.lower_name)
        {
            pending.remove(idx);
        }
    }
}

impl Server {
    #[allow(clippy::new_without_default)]
    #[must_use]
    pub fn new() -> Self {
        let auth_client = BASIC_CONFIG.online_mode.then(|| {
            reqwest::Client::builder()
                .connect_timeout(Duration::from_millis(u64::from(
                    advanced_config().networking.authentication.connect_timeout,
                )))
                .read_timeout(Duration::from_millis(u64::from(
                    advanced_config().networking.authentication.read_timeout,
                )))
                .build()
                .expect("Failed to to make reqwest client")
        });

        // First register the default commands. After that, plugins can put in their own.
        let command_dispatcher = RwLock::new(default_dispatcher());
        let world_path = BASIC_CONFIG.get_world_path();

        let block_registry = super::block::default_registry();

        let mut world = World::load(
            Dimension::Overworld.into_level(world_path.clone()),
            DimensionType::Overworld,
            block_registry.clone(),
        );

        let world_name = world_path.to_str().unwrap();
        world.signs = Default::default();
        *world.signs.get_mut() =
            crate::block::fixtures::load_signs(&world_path).expect("Cannot load signs");
        let restored = furnaces::load(&world_path).expect("Cannot load furnace inventories safely");
        world.devices = crate::block::interactive::Devices::load(&world_path);
        // Establish a baseline after a requested migration, before accepting clients.
        pumpkin_world::data::checkpoint::commit(&world_path)
            .expect("Cannot establish initial world checkpoint");
        let container_count = restored.len() as u32;
        world.open_containers = Arc::new(RwLock::new(crate::world::ContainerRegistry::from_map(
            restored,
        )));
        world.container_id = Arc::new(AtomicU32::new(container_count));

        let first = Arc::new(world);
        let mut worlds = vec![first.clone()];
        for (kind, dimension, folder) in [
            (Dimension::Nether, DimensionType::TheNether, "DIM-1"),
            (Dimension::End, DimensionType::TheEnd, "DIM1"),
        ] {
            let end = matches!(kind, Dimension::End);
            if end && !pumpkin_config::advanced_config().performance.allow_end {
                continue;
            }
            let path = world_path.join(folder);
            let mut level = kind.into_level(world_path.clone());
            level.set_realm(first.level.seed.0, end);
            let mut other = World::load(level, dimension, block_registry.clone());
            *other.signs.get_mut() =
                crate::block::fixtures::load_signs(&path).expect("Cannot load dimension signs");
            let restored = furnaces::load(&path).expect("Cannot load dimension inventories");
            first
                .container_id
                .fetch_max(restored.len() as u32, std::sync::atomic::Ordering::Relaxed);
            other.gamerules = first.gamerules.clone();
            other.container_id = first.container_id.clone();
            other.open_containers = Arc::new(RwLock::new(
                crate::world::ContainerRegistry::from_map(restored),
            ));
            pumpkin_world::data::checkpoint::commit(&path).expect("Cannot checkpoint dimension");
            worlds.push(Arc::new(other));
        }
        Self {
            cached_registry: Registry::get_synced(),
            open_containers: first.open_containers.clone(),
            drag_handler: DragHandler::new(),
            container_id: first.container_id.clone(),
            worlds: RwLock::new(worlds),
            checkpoint_gate: RwLock::new(()),
            dimensions: vec![
                DimensionType::Overworld,
                DimensionType::OverworldCaves,
                DimensionType::TheNether,
                DimensionType::TheEnd,
            ]
            .into_iter()
            .filter(|d| {
                pumpkin_config::advanced_config().performance.allow_end
                    || !matches!(d, DimensionType::TheEnd)
            })
            .collect(),
            command_dispatcher,
            block_registry,
            item_registry: super::item::items::default_registry(),
            auth_client,
            mojang_keys: Default::default(),
            key_store: KeyStore::new(),
            server_listing: Mutex::new(CachedStatus::new()),
            server_branding: CachedBranding::new(),
            bossbars: Mutex::new(CustomBossbars::load(&world_path).unwrap_or_else(|err| {
                log::error!(
                    "Cannot load custom bossbars, refusing overwrites until restart: {err}"
                );
                CustomBossbars::failed()
            })),
            defaultgamemode: Mutex::new(DefaultGamemode {
                gamemode: BASIC_CONFIG.default_gamemode,
            }),
            player_data_storage: ServerPlayerData::new(
                format!("{world_name}/playerdata"),
                Duration::from_secs(
                    advanced_config()
                        .player_data
                        .save_player_cron_interval
                        .max(1),
                ),
            ),
            tick_metrics: Default::default(),
            tick_control: Default::default(),
            timings: Default::default(),
            pending_logins: Default::default(),
            tasks: TaskTracker::new(),
        }
    }

    #[must_use]
    pub fn spawn_chunks(x0: i32, z0: i32) -> Box<[Vector2<i32>]> {
        Self::spawn_chunks_with_radius(x0, z0, 2)
    }

    pub(crate) fn spawn_chunks_with_radius(x0: i32, z0: i32, radius: i32) -> Box<[Vector2<i32>]> {
        let r = radius.clamp(0, 32) - 1;
        (-r..=r)
            .flat_map(|x| (-r..=r).map(move |z| Vector2::new(x + x0, z + z0)))
            .collect()
    }

    /// Spawns a task associated with this server. All tasks spawned with this method are awaited
    /// when the server stops. This means tasks should complete in a reasonable (no looping) amount of time.
    pub fn spawn_task<F>(&self, task: F) -> JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.tasks.spawn(task)
    }

    pub(crate) fn is_login_pending(&self, uuid: uuid::Uuid, name: &str) -> bool {
        let pending = self
            .pending_logins
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        pending
            .iter()
            .any(|(u, n)| *u == uuid || n.eq_ignore_ascii_case(name))
    }

    async fn has_online_player(&self, uuid: uuid::Uuid, name: &str) -> bool {
        let worlds = self.worlds.read().await.clone();
        for world in &worlds {
            let players = world.players.read().await;
            if players.contains_key(&uuid)
                || players
                    .values()
                    .any(|p| p.gameprofile.name.eq_ignore_ascii_case(name))
            {
                return true;
            }
        }
        false
    }

    /// Adds a new player to the server.
    ///
    /// This function takes an `Arc<Client>` representing the connected client and performs the following actions:
    ///
    /// 1. Generates a new entity ID for the player.
    /// 2. Determines the player's gamemode (defaulting to Survival if not specified in configuration).
    /// 3. **(TODO: Select default from config)** Selects the world for the player (currently uses the first world).
    /// 4. Creates a new `Player` instance using the provided information.
    /// 5. Adds the player to the chosen world.
    /// 6. **(TODO: Config if we want increase online)** Optionally updates server listing information based on the player's configuration.
    ///
    /// # Arguments
    ///
    /// * `client`: An `Arc<Client>` representing the connected client.
    ///
    /// # Returns
    ///
    /// A tuple containing:
    ///
    /// - `Arc<Player>`: A reference to the newly created player object.
    /// - `Arc<World>`: A reference to the world the player was added to.
    ///
    /// # Note
    ///
    /// You still have to spawn the `Player` in a `World` to let them join and make them visible.
    pub async fn add_player(&self, client: Client) -> Option<(Arc<Player>, Arc<World>)> {
        let Some((uuid, name)) = client
            .gameprofile
            .lock()
            .await
            .as_ref()
            .map(|p| (p.id, p.name.clone()))
        else {
            client.kick(TextComponent::text("No `GameProfile`")).await;
            return None;
        };
        let lower_name = name.to_ascii_lowercase();
        let pending_guard = {
            let mut pending = self
                .pending_logins
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if pending.iter().any(|(u, n)| *u == uuid || n == &lower_name) {
                None
            } else {
                pending.push((uuid, lower_name.clone()));
                Some(PendingLoginGuard {
                    pending: &self.pending_logins,
                    uuid,
                    lower_name,
                })
            }
        };
        let Some(_pending_guard) = pending_guard else {
            client
                .kick(TextComponent::translate(
                    "multiplayer.disconnect.duplicate_login",
                    [],
                ))
                .await;
            return None;
        };

        if self.has_online_player(uuid, &name).await {
            client
                .kick(TextComponent::translate(
                    "multiplayer.disconnect.duplicate_login",
                    [],
                ))
                .await;
            return None;
        }

        let gamemode = self.defaultgamemode.lock().await.gamemode;
        // Basically the default world
        // TODO: select default from config
        let world = self.worlds.read().await[0].clone();

        let mut player = Player::new(client, world.clone(), gamemode).await;

        // Load player data
        if let Err(e) = self
            .player_data_storage
            .handle_player_join(&mut player)
            .await
        {
            log::error!(
                "Failed to load player data for {}: {e}",
                player.gameprofile.id
            );
            player.client.kick(TextComponent::text("Your player data could not be loaded. Please contact the server administrator.")).await;
            return None;
        }

        let world = if player.saved_realm != 0 {
            let target = self
                .worlds
                .read()
                .await
                .iter()
                .find(|w| w.dimension_type as i32 == player.saved_realm)
                .cloned();
            if let Some(target) = target {
                *player.living_entity.entity.world.write().await = target.clone();
                target
            } else {
                player
                    .has_played_before
                    .store(false, std::sync::atomic::Ordering::Relaxed);
                world
            }
        } else {
            world
        };
        // Wrap in Arc after data is loaded
        let player = Arc::new(player);

        send_cancellable! {{
            PlayerLoginEvent::new(player.clone(), TextComponent::text("You have been kicked from the server"));
            'after: {
                let worlds = self.worlds.read().await.clone();
                let mut duplicate = false;
                for other in &worlds {
                    if Arc::ptr_eq(other, &world) {
                        continue;
                    }
                    let players = other.players.read().await;
                    if players.contains_key(&player.gameprofile.id)
                        || players.values().any(|existing| {
                            existing
                                .gameprofile
                                .name
                                .eq_ignore_ascii_case(&player.gameprofile.name)
                        })
                    {
                        duplicate = true;
                        break;
                    }
                }
                if duplicate
                    || !world
                        .add_player(player.gameprofile.id, player.clone())
                        .await
                {
                    player
                        .kick(TextComponent::translate(
                            "multiplayer.disconnect.duplicate_login",
                            [],
                        ))
                        .await;
                    return None;
                }
                // TODO: Config if we want increase online
                let server_listing = player
                    .client
                    .config
                    .lock()
                    .await
                    .as_ref()
                    .is_some_and(|config| config.server_listing);
                if server_listing {
                    // TODO: Config so we can also just ignore this hehe
                    self.server_listing.lock().await.add_player();
                }

                Some((player, world))
            }

            'cancelled: {
                player.kick(event.kick_message).await;
                None
            }
        }}
    }

    pub async fn remove_player(&self) {
        // TODO: Config if we want decrease online
        self.server_listing.lock().await.remove_player();
    }

    pub async fn shutdown(&self) -> bool {
        self.tasks.close();
        log::debug!("Awaiting tasks for server");
        self.tasks.wait().await;
        log::debug!("Done awaiting tasks for server");
        let _gate = self.checkpoint_gate.write().await;
        if !self.save_state(true).await {
            return false;
        }
        for world in self.worlds.read().await.iter() {
            if let Err(err) = pumpkin_world::data::checkpoint::finish(world.level.root()) {
                log::error!("Cannot mark world shutdown clean: {err}");
                return false;
            }
        }
        true
    }

    async fn save_state(&self, shutdown: bool) -> bool {
        let mut complete = self.player_data_storage.retry_pending().await;
        if !shutdown && let Err(err) = self.player_data_storage.save_all_players(self).await {
            log::error!("Cannot checkpoint player profiles: {err}");
            complete = false;
        }

        for world in self.worlds.read().await.iter() {
            if let Err(err) =
                furnaces::save(world.level.root(), &*world.open_containers.read().await).await
            {
                complete = false;
                log::error!("Failed to save furnace inventories: {err}");
            }
        }
        if let Err(err) = self
            .bossbars
            .lock()
            .await
            .save(&BASIC_CONFIG.get_world_path())
        {
            complete = false;
            log::error!("Failed to save custom bossbars: {err}");
        }
        if !shutdown && !complete {
            return false;
        }
        for world in self.worlds.read().await.iter() {
            complete &= world.save_world(shutdown).await;
        }
        complete
    }

    pub async fn try_get_container(
        &self,
        player_id: EntityId,
        container_id: u64,
    ) -> Option<Arc<Mutex<Box<dyn Container>>>> {
        let open_containers = self.open_containers.read().await;
        open_containers
            .get(&container_id)?
            .try_open(player_id)
            .cloned()
    }

    /// Returns the first id with a matching location and block type. If this is used with unique
    /// blocks, the output will return a random result.
    pub async fn get_container_id(&self, location: BlockPos, block: Block) -> Option<u32> {
        let open_containers = self.open_containers.read().await;
        if let Some((id, _)) = open_containers.by_pos_block(location, block.id) {
            log::debug!("Found container id: {id}");
            return Some(id as u32);
        }
        None
    }

    pub async fn get_all_container_ids(
        &self,
        location: BlockPos,
        block: Block,
    ) -> Option<Vec<u32>> {
        let open_containers = self.open_containers.read().await;
        let mut matching_container_ids: Vec<u32> = vec![];
        for &id in open_containers.ids_at(location) {
            if let Some(container) = open_containers.get(&id)
                && container.is_location(location)
                && let Some(container_block) = container.get_block()
                && (container_block.id == block.id
                    || (container_block.name.ends_with("anvil") && block.name.ends_with("anvil")))
            {
                log::debug!("Found matching container id: {id}");
                matching_container_ids.push(id as u32);
            }
        }

        Some(matching_container_ids)
    }

    /// Broadcasts a packet to all players in all worlds.
    ///
    /// This function sends the specified packet to every connected player in every world managed by the server.
    ///
    /// # Arguments
    ///
    /// * `packet`: A reference to the packet to be broadcast. The packet must implement the `ClientPacket` trait.
    pub async fn broadcast_packet_all<P>(&self, packet: &P)
    where
        P: ClientPacket,
    {
        let mut packet_buf = Vec::new();
        if let Err(err) = packet.write(&mut packet_buf) {
            log::error!("Failed to serialize packet {}: {}", P::PACKET_ID, err);
            return;
        }
        let packet_data: Bytes = packet_buf.into();

        let worlds: Vec<_> = self.worlds.read().await.clone();
        for world in worlds {
            let recipients: Vec<_> = world.players.read().await.values().cloned().collect();
            for player in recipients {
                player.client.enqueue_packet_data(packet_data.clone()).await;
            }
        }
    }

    pub async fn broadcast_message(
        &self,
        message: &TextComponent,
        sender_name: &TextComponent,
        chat_type: u32,
        target_name: Option<&TextComponent>,
    ) {
        send_cancellable! {{
            ServerBroadcastEvent::new(message.clone(), sender_name.clone());

            'after: {
                for world in self.worlds.read().await.iter() {
                    world
                        .broadcast_message(&event.message, &event.sender, chat_type, target_name)
                        .await;
                }
            }
        }}
    }

    /// Searches for a player by their username across all worlds.
    ///
    /// This function iterates through each world managed by the server and attempts to find a player with the specified username.
    /// If a player is found in any world, it returns an `Arc<Player>` reference to that player. Otherwise, it returns `None`.
    ///
    /// # Arguments
    ///
    /// * `name`: The username of the player to search for.
    ///
    /// # Returns
    ///
    /// An `Option<Arc<Player>>` containing the player if found, or `None` if not found.
    pub async fn get_player_by_name(&self, name: &str) -> Option<Arc<Player>> {
        for world in self.worlds.read().await.iter() {
            if let Some(player) = world.get_player_by_name(name).await {
                return Some(player);
            }
        }
        None
    }

    pub async fn get_players_by_ip(&self, ip: IpAddr) -> Vec<Arc<Player>> {
        let mut players = Vec::<Arc<Player>>::new();

        for world in self.worlds.read().await.iter() {
            for player in world.players.read().await.values() {
                if player.client.address.lock().await.ip() == ip {
                    players.push(player.clone());
                }
            }
        }

        players
    }

    /// Returns all players from all worlds.
    pub async fn get_all_players(&self) -> Vec<Arc<Player>> {
        let mut players = Vec::<Arc<Player>>::new();

        for world in self.worlds.read().await.iter() {
            for player in world.players.read().await.values() {
                players.push(player.clone());
            }
        }

        players
    }

    /// Returns a random player from any of the worlds, or `None` if all worlds are empty.
    pub async fn get_random_player(&self) -> Option<Arc<Player>> {
        let players = self.get_all_players().await;

        players.choose(&mut rand::thread_rng()).map(Arc::<_>::clone)
    }

    /// Searches for a player by their UUID across all worlds.
    ///
    /// This function iterates through each world managed by the server and attempts to find a player with the specified UUID.
    /// If a player is found in any world, it returns an `Arc<Player>` reference to that player. Otherwise, it returns `None`.
    ///
    /// # Arguments
    ///
    /// * `id`: The UUID of the player to search for.
    ///
    /// # Returns
    ///
    /// An `Option<Arc<Player>>` containing the player if found, or `None` if not found.
    pub async fn get_player_by_uuid(&self, id: uuid::Uuid) -> Option<Arc<Player>> {
        for world in self.worlds.read().await.iter() {
            if let Some(player) = world.get_player_by_uuid(id).await {
                return Some(player);
            }
        }
        None
    }

    /// Counts the total number of players across all worlds.
    ///
    /// This function iterates through each world and sums up the number of players currently connected to that world.
    ///
    /// # Returns
    ///
    /// The total number of players connected to the server.
    pub async fn get_player_count(&self) -> usize {
        let mut count = 0;
        for world in self.worlds.read().await.iter() {
            count += world.players.read().await.len();
        }
        count
    }

    /// Similar to [`Server::get_player_count`] >= n, but may be more efficient since it stops its iteration through all worlds as soon as n players were found.
    pub async fn has_n_players(&self, n: usize) -> bool {
        let mut count = 0;
        for world in self.worlds.read().await.iter() {
            count += world.players.read().await.len();
            if count >= n {
                return true;
            }
        }
        false
    }

    /// Generates a new container id.
    pub fn new_container_id(&self) -> u32 {
        self.container_id.fetch_add(1, Ordering::SeqCst)
    }

    pub fn get_branding(&self) -> CPluginMessage<'_> {
        self.server_branding.get_branding()
    }

    pub fn get_status(&self) -> &Mutex<CachedStatus> {
        &self.server_listing
    }

    pub fn encryption_request<'a>(
        &'a self,
        verification_token: &'a [u8; 4],
        should_authenticate: bool,
    ) -> CEncryptionRequest<'a> {
        self.key_store
            .encryption_request("", verification_token, should_authenticate)
    }

    pub fn decrypt(&self, data: &[u8]) -> Result<Vec<u8>, EncryptionError> {
        self.key_store.decrypt(data)
    }

    pub fn digest_secret(&self, secret: &[u8]) -> String {
        self.key_store.get_digest(secret)
    }

    pub async fn send_server_data(&self, player: &Player) {
        let (motd, icon) = {
            let status = self.server_listing.lock().await;
            (
                TextComponent::text(status.motd().to_string()),
                status.icon_bytes().map(|b| b.to_vec()),
            )
        };
        player
            .client
            .enqueue_packet(&pumpkin_protocol::client::play::CServerData {
                motd: &motd,
                icon: icon.as_deref(),
            })
            .await;
    }

    pub async fn sync_tick_state_to_player(&self, player: &Player) {
        let (tick_rate, is_frozen, step_ticks) = {
            let ctl = self.tick_control.lock().unwrap_or_else(|e| e.into_inner());
            (ctl.tick_rate, ctl.frozen, ctl.step_ticks)
        };
        player
            .client
            .enqueue_packet(&pumpkin_protocol::client::play::CTickingState {
                tick_rate,
                is_frozen,
            })
            .await;
        if step_ticks > 0 {
            player
                .client
                .enqueue_packet(&pumpkin_protocol::client::play::CTickingStep {
                    tick_steps: step_ticks.into(),
                })
                .await;
        }
    }

    pub(crate) fn current_tick_rate(&self) -> f32 {
        self.tick_control
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .tick_rate
    }

    pub async fn set_tick_rate(&self, rate: f32) {
        let clamped = rate.clamp(1.0, 10_000.0);
        let is_frozen = {
            let mut ctl = self.tick_control.lock().unwrap_or_else(|e| e.into_inner());
            ctl.tick_rate = clamped;
            ctl.frozen
        };
        let packet = pumpkin_protocol::client::play::CTickingState {
            tick_rate: clamped,
            is_frozen,
        };
        for world in self.worlds.read().await.iter() {
            world.broadcast_packet_all(&packet).await;
        }
    }

    pub async fn set_tick_frozen(&self, frozen: bool) {
        let tick_rate = {
            let mut ctl = self.tick_control.lock().unwrap_or_else(|e| e.into_inner());
            ctl.frozen = frozen;
            if !frozen {
                ctl.step_ticks = 0;
            }
            ctl.tick_rate
        };
        let packet = pumpkin_protocol::client::play::CTickingState {
            tick_rate,
            is_frozen: frozen,
        };
        for world in self.worlds.read().await.iter() {
            world.broadcast_packet_all(&packet).await;
        }
    }

    pub async fn step_ticks(&self, steps: i32) {
        let steps = steps.max(0);
        {
            let mut ctl = self.tick_control.lock().unwrap_or_else(|e| e.into_inner());
            ctl.frozen = true;
            ctl.step_ticks = steps;
        }
        let packet = pumpkin_protocol::client::play::CTickingStep {
            tick_steps: steps.into(),
        };
        for world in self.worlds.read().await.iter() {
            world.broadcast_packet_all(&packet).await;
        }
    }

    pub(crate) async fn broadcast_debug_sample(&self, samples: [i64; 4]) {
        let packet = pumpkin_protocol::client::play::CDebugSample {
            samples: &samples,
            sample_type: pumpkin_protocol::codec::var_int::VarInt(0),
        };
        for world in self.worlds.read().await.iter() {
            let subscribers: Vec<Arc<Player>> = world
                .players
                .read()
                .await
                .values()
                .filter(|p| p.debug_sample_subscribed.load(Ordering::Relaxed))
                .cloned()
                .collect();
            for player in subscribers {
                player.client.enqueue_packet(&packet).await;
            }
        }
    }

    async fn tick(&self) {
        for world in self.worlds.read().await.iter() {
            world.tick(self).await;
        }

        if self.player_data_storage.checkpoint_due() {
            let _gate = self.checkpoint_gate.write().await;
            if !self.save_state(false).await {
                log::error!("Checkpoint not published. Previous generation retained");
                self.player_data_storage.retry_later();
            }
        }
    }
}

impl World {
    pub async fn try_get_container(
        &self,
        player_id: EntityId,
        container_id: u64,
    ) -> Option<Arc<Mutex<Box<dyn Container>>>> {
        let open_containers = self.open_containers.read().await;
        open_containers
            .get(&container_id)?
            .try_open(player_id)
            .cloned()
    }

    /// Returns the first id with a matching location and block type. If this is used with unique
    /// blocks, the output will return a random result.
    pub async fn get_container_id(&self, location: BlockPos, block: Block) -> Option<u32> {
        let open_containers = self.open_containers.read().await;
        if let Some((id, _)) = open_containers.by_pos_block(location, block.id) {
            log::debug!("Found container id: {id}");
            return Some(id as u32);
        }
        None
    }

    pub async fn get_all_container_ids(
        &self,
        location: BlockPos,
        block: Block,
    ) -> Option<Vec<u32>> {
        let open_containers = self.open_containers.read().await;
        let mut matching_container_ids: Vec<u32> = vec![];
        for &id in open_containers.ids_at(location) {
            if let Some(container) = open_containers.get(&id)
                && container.is_location(location)
                && let Some(container_block) = container.get_block()
                && (container_block.id == block.id
                    || (container_block.name.ends_with("anvil") && block.name.ends_with("anvil")))
            {
                log::debug!("Found matching container id: {id}");
                matching_container_ids.push(id as u32);
            }
        }

        Some(matching_container_ids)
    }
}
