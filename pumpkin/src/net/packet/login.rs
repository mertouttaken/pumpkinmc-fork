use std::sync::LazyLock;

use pumpkin_config::{BASIC_CONFIG, advanced_config};
use pumpkin_protocol::{
    ConnectionState, KnownPack, Label, Link, LinkType,
    client::{
        config::{CConfigAddResourcePack, CConfigServerLinks, CKnownPacks},
        login::CSetCompression,
    },
    codec::var_int::VarInt,
    server::login::{SEncryptionResponse, SLoginPluginResponse, SLoginStart},
};
use pumpkin_util::text::TextComponent;
use uuid::Uuid;

use crate::{
    net::{
        Client, GameProfile,
        authentication::{self, AuthError},
        offline_uuid,
        packet::is_valid_player_name,
        proxy::{bungeecord, velocity},
    },
    server::Server,
};

static LINKS: LazyLock<Vec<Link>> = LazyLock::new(|| {
    let mut links: Vec<Link> = Vec::new();

    let bug_report = &advanced_config().server_links.bug_report;
    if !bug_report.is_empty() {
        links.push(Link::new(Label::BuiltIn(LinkType::BugReport), bug_report));
    }

    let support = &advanced_config().server_links.support;
    if !support.is_empty() {
        links.push(Link::new(Label::BuiltIn(LinkType::Support), support));
    }

    let status = &advanced_config().server_links.status;
    if !status.is_empty() {
        links.push(Link::new(Label::BuiltIn(LinkType::Status), status));
    }

    let feedback = &advanced_config().server_links.feedback;
    if !feedback.is_empty() {
        links.push(Link::new(Label::BuiltIn(LinkType::Feedback), feedback));
    }

    let community = &advanced_config().server_links.community;
    if !community.is_empty() {
        links.push(Link::new(Label::BuiltIn(LinkType::Community), community));
    }

    let website = &advanced_config().server_links.website;
    if !website.is_empty() {
        links.push(Link::new(Label::BuiltIn(LinkType::Website), website));
    }

    let forums = &advanced_config().server_links.forums;
    if !forums.is_empty() {
        links.push(Link::new(Label::BuiltIn(LinkType::Forums), forums));
    }

    let news = &advanced_config().server_links.news;
    if !news.is_empty() {
        links.push(Link::new(Label::BuiltIn(LinkType::News), news));
    }

    let announcements = &advanced_config().server_links.announcements;
    if !announcements.is_empty() {
        links.push(Link::new(
            Label::BuiltIn(LinkType::Announcements),
            announcements,
        ));
    }

    for (key, value) in &advanced_config().server_links.custom {
        links.push(Link::new(
            Label::TextComponent(TextComponent::text(key).into()),
            value,
        ));
    }
    links
});

impl Client {
    pub async fn handle_login_start(&self, server: &Server, login_start: SLoginStart) {
        log::debug!("login start");

        // Don't allow new logons when the server is full.
        // If `max_players` is set to zero, then there is no max player count enforced.
        // TODO: If client is an operator or has otherwise suitable elevated permissions, allow the client to bypass this requirement.
        let max_players = BASIC_CONFIG.max_players;
        if max_players > 0 && server.get_player_count().await >= max_players as usize {
            self.kick(TextComponent::text(
                pumpkin_config::advanced_config()
                    .messages
                    .server_full
                    .clone(),
            ))
            .await;
            return;
        }

        if !is_valid_player_name(&login_start.name) {
            self.kick(TextComponent::text("Invalid characters in username"))
                .await;
            return;
        }
        // Default game profile, when no online mode
        // TODO: Make offline UUID
        let proxy = &advanced_config().networking.proxy;
        if proxy.enabled {
            if proxy.velocity.enabled {
                velocity::velocity_login(self).await;
            } else if proxy.bungeecord.enabled {
                let server_address = self.server_address.lock().await.clone();
                match bungeecord::bungeecord_login(&self.address, &server_address, login_start.name)
                    .await
                {
                    Ok((_ip, profile)) => {
                        // self.address.lock() = ip;
                        self.finish_login(Some(server), profile).await;
                    }
                    Err(error) => self.kick(TextComponent::text(error.to_string())).await,
                }
            }
        } else {
            let id = if BASIC_CONFIG.online_mode {
                login_start.uuid
            } else {
                offline_uuid(&login_start.name).expect("This is very not safe and bad")
            };

            let profile = GameProfile {
                id,
                name: login_start.name,
                properties: vec![],
                profile_actions: None,
            };

            if advanced_config().networking.packet_compression.enabled {
                self.enable_compression().await;
            }

            if BASIC_CONFIG.encryption {
                *self.gameprofile.lock().await = Some(profile);
                let verify_token: [u8; 4] = rand::random();
                // Wait until we have sent the encryption packet to the client
                self.send_packet_now(
                    &server.encryption_request(&verify_token, BASIC_CONFIG.online_mode),
                )
                .await;
            } else {
                self.finish_login(Some(server), profile).await;
            }
        }
    }

    pub async fn handle_encryption_response(
        &self,
        server: &Server,
        encryption_response: SEncryptionResponse,
    ) {
        log::debug!("Handling encryption");
        let Ok(shared_secret) = server.decrypt(&encryption_response.shared_secret) else {
            self.kick(TextComponent::text("Invalid encryption response"))
                .await;
            return;
        };

        if let Err(error) = self.set_encryption(&shared_secret).await {
            self.kick(TextComponent::text(error.to_string())).await;
            return;
        }

        let Some(mut profile) = self.gameprofile.lock().await.clone() else {
            self.kick(TextComponent::text("No `GameProfile`")).await;
            return;
        };

        if BASIC_CONFIG.online_mode {
            // Online mode auth
            match self
                .authenticate(server, &shared_secret, &profile.name)
                .await
            {
                Ok(new_profile) => profile = new_profile,
                Err(error) => {
                    self.kick(match error {
                        AuthError::FailedResponse => {
                            TextComponent::translate("multiplayer.disconnect.authservers_down", [])
                        }
                        AuthError::UnverifiedUsername => TextComponent::translate(
                            "multiplayer.disconnect.unverified_username",
                            [],
                        ),
                        e => TextComponent::text(e.to_string()),
                    })
                    .await;
                    return;
                }
            }
        }

        self.finish_login(Some(server), profile).await;
    }

    async fn enable_compression(&self) {
        let compression = advanced_config().networking.packet_compression.info.clone();
        // We want to wait until we have sent the compression packet to the client
        self.send_packet_now(&CSetCompression::new(compression.threshold.into()))
            .await;
        self.set_compression(compression).await;
    }

    async fn reject_duplicate_login(&self, server: &Server, profile: &GameProfile) -> bool {
        // Don't allow duplicate UUIDs
        if let Some(online_player) = server.get_player_by_uuid(profile.id).await {
            let incoming_addr = *self.address.lock().await;
            let online_addr = *online_player.client.address.lock().await;
            log::debug!(
                "Player (IP '{}', username '{}') tried to log in with the same UUID ('{}') as an online player (IP '{}', username '{}')",
                incoming_addr,
                &profile.name,
                &profile.id,
                online_addr,
                &online_player.gameprofile.name
            );
            self.kick(TextComponent::translate(
                "multiplayer.disconnect.duplicate_login",
                [],
            ))
            .await;
            return true;
        }

        // Don't allow a duplicate username (case-insensitive)
        if let Some(online_player) = server.get_player_by_name(&profile.name).await {
            let incoming_addr = *self.address.lock().await;
            let online_addr = *online_player.client.address.lock().await;
            log::debug!(
                "A player (IP '{}', attempted username '{}') tried to log in with the same username as an online player (UUID '{}', IP '{}', username '{}')",
                incoming_addr,
                &profile.name,
                &online_player.gameprofile.id,
                online_addr,
                &online_player.gameprofile.name
            );
            self.kick(TextComponent::translate(
                "multiplayer.disconnect.duplicate_login",
                [],
            ))
            .await;
            return true;
        }

        if server.is_login_pending(profile.id, &profile.name) {
            let incoming_addr = *self.address.lock().await;
            log::debug!(
                "Player (IP '{}', username '{}', UUID '{}') tried to log in while another login for the same account is in progress",
                incoming_addr,
                &profile.name,
                &profile.id
            );
            self.kick(TextComponent::translate(
                "multiplayer.disconnect.duplicate_login",
                [],
            ))
            .await;
            return true;
        }

        false
    }

    async fn finish_login(&self, server: Option<&Server>, profile: GameProfile) {
        if let Some(server) = server
            && self.reject_duplicate_login(server, &profile).await
        {
            return;
        }
        *self.gameprofile.lock().await = Some(profile.clone());
        self.session_event(crate::net::session::SessionMessage::Ready)
            .await;
        self.send_login_when_ready(&profile).await;
    }

    async fn authenticate(
        &self,
        server: &Server,
        shared_secret: &[u8],
        username: &str,
    ) -> Result<GameProfile, AuthError> {
        if let Some(auth_client) = &server.auth_client {
            let hash = server.digest_secret(shared_secret);
            let ip = self.address.lock().await.ip();
            let profile = authentication::authenticate(username, &hash, &ip, auth_client).await?;

            // Check if the player should join
            if let Some(actions) = &profile.profile_actions {
                if advanced_config()
                    .networking
                    .authentication
                    .player_profile
                    .allow_banned_players
                {
                    for allowed in &advanced_config()
                        .networking
                        .authentication
                        .player_profile
                        .allowed_actions
                    {
                        if !actions.contains(allowed) {
                            return Err(AuthError::DisallowedAction);
                        }
                    }
                    if !actions.is_empty() {
                        return Err(AuthError::Banned);
                    }
                } else if !actions.is_empty() {
                    return Err(AuthError::Banned);
                }
            }
            // Validate textures
            for property in &profile.properties {
                authentication::validate_textures(
                    property,
                    &advanced_config().networking.authentication.textures,
                )
                .map_err(AuthError::TextureError)?;
            }
            return Ok(profile);
        }
        Err(AuthError::MissingAuthClient)
    }

    pub async fn handle_plugin_response(&self, plugin_response: SLoginPluginResponse) {
        log::debug!("Handling plugin");
        let velocity_config = &advanced_config().networking.proxy.velocity;
        if velocity_config.enabled {
            let port = self.address.lock().await.port();
            match velocity::receive_velocity_plugin_response(port, velocity_config, plugin_response)
            {
                Ok((profile, new_address)) => {
                    *self.address.lock().await = new_address;
                    self.finish_login(None, profile).await;
                }
                Err(error) => self.kick(TextComponent::text(error.to_string())).await,
            }
        }
    }

    pub async fn send_play_links(&self) -> bool {
        use pumpkin_protocol::client::play::CPlayServerLinks;
        self.try_enqueue_play(&CPlayServerLinks::new(&VarInt(LINKS.len() as i32), &LINKS))
            .await
    }

    pub async fn handle_login_acknowledged(&self, server: &Server) {
        log::debug!("Handling login acknowledgement");
        self.connection_state.store(ConnectionState::Config);
        let profile = self.gameprofile.lock().await.clone();
        if let Some(profile) = profile
            && self.reject_duplicate_login(server, &profile).await
        {
            return;
        }
        use pumpkin_protocol::client::config::{CConfigKeepAlive, CConfigPing, CEnabledFeatures};
        let id = rand::random::<i64>();
        *self.config_keep_alive.lock().await = Some((id, std::time::Instant::now()));
        self.send_control(&CConfigKeepAlive { id }).await;
        let id = rand::random::<i32>();
        *self.config_ping.lock().await = Some((id, std::time::Instant::now()));
        self.send_control(&CConfigPing { id }).await;
        self.send_control(&CEnabledFeatures {
            minecart_improvements: pumpkin_config::advanced_config().minecart_improvements,
        })
        .await;
        self.send_control(&server.get_branding()).await;

        if advanced_config().server_links.enabled {
            self.send_control(&CConfigServerLinks::new(
                &VarInt(LINKS.len() as i32),
                &LINKS,
            ))
            .await;
        }

        self.session_event(crate::net::session::SessionMessage::Ready)
            .await;
        let resource_config = &advanced_config().resource_pack;
        if resource_config.enabled {
            let uuid = Uuid::new_v3(&uuid::Uuid::NAMESPACE_DNS, resource_config.url.as_bytes());
            let resource_pack = CConfigAddResourcePack::new(
                &uuid,
                &resource_config.url,
                &resource_config.sha1,
                resource_config.force,
                if resource_config.prompt_message.is_empty() {
                    None
                } else {
                    Some(TextComponent::text(&resource_config.prompt_message))
                },
            );

            if self.expect_pack(uuid, resource_config.force).await {
                self.send_control(&resource_pack).await;
            }
        }
        self.advance_configuration().await;
        log::debug!("login acknowledged");
    }

    /// Send the known data packs to the client.
    pub async fn send_known_packs(&self) {
        if self
            .packs_requested
            .swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            return;
        }
        self.send_control(&CKnownPacks::new(&[KnownPack {
            namespace: "minecraft",
            id: "core",
            version: "1.21.4",
        }]))
        .await;
    }
}
