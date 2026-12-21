use std::num::NonZeroU8;

use crate::{
    entity::player::{ChatMode, Hand},
    net::{Client, PlayerConfig},
    server::Server,
};
use pumpkin_protocol::ser::NetworkReadExt;

use pumpkin_protocol::{
    ConnectionState,
    client::config::{CFinishConfig, CRegistryData},
    server::config::{SClientInformationConfig, SConfigResourcePack, SKnownPacks, SPluginMessage},
};
use pumpkin_util::text::TextComponent;

impl Client {
    pub(crate) async fn check_config_reply<T: PartialEq>(
        &self,
        slot: &tokio::sync::Mutex<Option<(T, std::time::Instant)>>,
        id: T,
    ) -> Result<(), pumpkin_protocol::ser::ReadingError> {
        let mut pending = slot.lock().await;
        if let Some((expected, start)) = pending.as_ref()
            && *expected == id
        {
            log::debug!(
                "Configuration reply from {} in {:?}",
                self.id,
                start.elapsed()
            );
            *pending = None;
            Ok(())
        } else {
            Err(pumpkin_protocol::ser::ReadingError::Message(
                "Unexpected configuration reply".into(),
            ))
        }
    }

    pub async fn handle_client_information_config(
        &self,
        client_information: SClientInformationConfig,
    ) {
        log::debug!("Handling client settings");
        if !(0..=2).contains(&client_information.particle_status.0) {
            self.kick(TextComponent::text("Invalid particle preference"))
                .await;
            return;
        }
        if client_information.view_distance <= 0 {
            self.kick(TextComponent::text(
                "Cannot have zero or negative view distance!",
            ))
            .await;
            return;
        }

        if let (Ok(main_hand), Ok(chat_mode)) = (
            Hand::try_from(client_information.main_hand.0),
            ChatMode::try_from(client_information.chat_mode.0),
        ) {
            *self.config.lock().await = Some(PlayerConfig {
                locale: client_information.locale,
                view_distance: unsafe {
                    NonZeroU8::new_unchecked(client_information.view_distance as u8)
                },
                chat_mode,
                chat_colors: client_information.chat_colors,
                skin_parts: client_information.skin_parts,
                main_hand,
                text_filtering: client_information.text_filtering,
                server_listing: client_information.server_listing,
                particle_status: client_information.particle_status.0,
            });
        } else {
            self.kick(TextComponent::text("Invalid hand or chat type"))
                .await;
        }
    }

    pub async fn handle_plugin_message(&self, plugin_message: SPluginMessage) {
        if plugin_message.channel.to_string() == "minecraft:brand" {
            let mut input = &plugin_message.data[..];
            match input.get_string_bounded(32767) {
                Ok(brand) if input.is_empty() => *self.brand.lock().await = Some(brand),
                _ => {
                    self.kick(TextComponent::text("Invalid client brand")).await;
                    return;
                }
            }
        }
        self.session_event(crate::net::session::SessionMessage::Payload(
            plugin_message.channel,
            plugin_message.data,
        ))
        .await;
        self.advance_configuration().await;
    }

    pub async fn handle_resource_pack_response(&self, packet: SConfigResourcePack) {
        if self.pack_status(packet.uuid, packet.result.0).await
            && !self.closed.load(std::sync::atomic::Ordering::Acquire)
        {
            self.advance_configuration().await;
        }
    }

    pub async fn handle_known_packs(&self, server: &Server, _config_acknowledged: SKnownPacks) {
        log::debug!("Handling known packs");
        for registry in &server.cached_registry {
            self.send_control(&CRegistryData::new(
                &registry.registry_id,
                &registry.registry_entries,
            ))
            .await;
        }

        // Only reference definitions the client acknowledged from the 1.21.4 core pack.
        let core = _config_acknowledged.core;
        if core {
            use pumpkin_protocol::{client::config::RegistryEntry, codec::identifier::Identifier};
            let horns: Vec<_> = pumpkin_registry::SYNCED_REGISTRIES
                .instrument
                .keys()
                .map(|name| RegistryEntry {
                    entry_id: Identifier::vanilla(name),
                    data: None,
                })
                .collect();
            self.send_control(&CRegistryData::new(
                &Identifier::vanilla("instrument"),
                &horns,
            ))
            .await;
            let entries: Vec<_> = pumpkin_registry::SYNCED_REGISTRIES
                .enchantment
                .keys()
                .map(|name| RegistryEntry {
                    entry_id: Identifier::vanilla(name),
                    data: None,
                })
                .collect();
            self.send_control(&CRegistryData::new(
                &Identifier::vanilla("enchantment"),
                &entries,
            ))
            .await;
        }
        // Local enchantment JSON refers to these tags while the client binds registries.
        // Send one complete update after the registry entries and before FinishConfig.
        use pumpkin_data::tag::RegistryKey;
        use pumpkin_protocol::client::config::CUpdateTags;
        let mut tags = vec![
            RegistryKey::Block,
            RegistryKey::Fluid,
            RegistryKey::Item,
            RegistryKey::EntityType,
        ];
        if core {
            tags.push(RegistryKey::Enchantment);
            tags.push(RegistryKey::BannerPattern);
        }
        self.send_control(&CUpdateTags::new(&tags, crate::net::dynamic_tag_id))
            .await;
        // We are done with configuring
        log::debug!("Finished config");
        self.send_control(&CFinishConfig).await;
        self.session
            .config_finished
            .store(true, std::sync::atomic::Ordering::Release);
    }

    pub async fn handle_config_acknowledged(&self) {
        log::debug!("Handling config acknowledgement");
        self.connection_state.store(ConnectionState::Play);

        if self.play_paused() {
            return;
        }
        if let Some(reason) = self.can_not_join().await {
            self.kick(reason).await;
            return;
        }

        self.make_player
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}
