# Minecraft Java 1.21.4 Packet Audit

Pumpkin fork • Protocol 769 • December 15, 2026

All 234 direction, stage and packet combinations from [assets/packets.json](../assets/packets.json) were audited: 78 serverbound and 156 clientbound. Only the client sends packets during handshake. Counts are based on source inspection; initial phase baselines are preserved in [packet-phases.md](packet-phases.md). End-to-end testing has not been run for all packets.

## How to Read Coverage

- **Wired** rows have an active receive or send path in the corresponding stage. This does not mean every field, gameplay rule or edge case has been verified in game.
- **Partial** rows are missing a sub-operation, persistence, validation or send hook (including defined-only packet types).
- **Missing** rows have no packet-specific handler. Some packets are only required when specific features are enabled.
- Play-stage [PacketReceiveEvent and PacketSendEvent](../pumpkin/src/plugin/api/events/network.rs) expose raw payloads and cancellation for existing traffic; their presence does not change a packet's classification.

## Stage Summary

| Direction | Stage | Wired | Partial | Missing | Total |
| --- | --- | ---: | ---: | ---: | ---: |
| Serverbound | handshake | 1 | 0 | 0 | 1 |
| Serverbound | status | 2 | 0 | 0 | 2 |
| Serverbound | login | 5 | 0 | 0 | 5 |
| Serverbound | config | 8 | 0 | 0 | 8 |
| Serverbound | play | 62 | 0 | 0 | 62 |
| Clientbound | status | 2 | 0 | 0 | 2 |
| Clientbound | login | 6 | 0 | 0 | 6 |
| Clientbound | config | 17 | 0 | 0 | 17 |
| Clientbound | play | 131 | 0 | 0 | 131 |
| **Total** | All | 234 | 0 | 0 | 234 |

## References and Differences

Spigot API 1.21.4 sources (`spigot-api214-sources.jar`) provide Bukkit events and plugin messaging interfaces such as `PluginMessageListener.java`; a single Bukkit event may arise from multiple packets. Network IDs follow the ordering used by [Pumpkin's packet generator](../pumpkin-data/build/packet.rs). Equivalent names from the local `proto214.yml` schema appear in the third column (`·` denotes an identical name). Purpur `ver/1.21.4` (`51aafbc`) `ServerGamePacketListenerImpl.java.patch` provides reference examples for book and entity queries.

Three additional entries exist in the local schema outside the registry list and are excluded from the totals above:

| Direction & Stage | ID | Schema Name | Result |
| --- | --- | --- | --- |
| Serverbound, handshake | `0xFE` | `legacy_server_list_ping` | Legacy server list ping; no handler in the modern handshake path. |
| Serverbound, config | `0x08` | `custom_report_details` | Extra schema entry only; no registry entry or handler in this direction. |
| Serverbound, config | `0x09` | `server_links` | Extra schema entry only; no registry entry or handler in this direction. |

## Findings Affecting Gameplay

1. [Command handling](../pumpkin/src/net/extra_play.rs) and [chat verification](../pumpkin/src/net/chat.rs) verify online-mode sessions against Mojang `playerCertificateKeys`, track a 20-slot acknowledgment chain (`LastSeenValidator`) and verify RSA-SHA256 chat and signed command argument signatures. Unverified or offline messages fall back to `disguised_chat`.
2. Bundle selection is temporary per player. [Right-click handling](../pumpkin/src/net/container.rs) revalidates current bundle contents; selection does not reorder contents until extraction and is invalidated on window change.
3. The four [movement packets](../pumpkin-protocol/src/server/play/mod.rs) store on-ground and horizontal-collision flags independently (`2` indicates horizontal collision without marking the player on ground). Client settings in both stages also read the particle preference.
4. Statistics (`client_command` action 1 → `award_stats`) and advancement tab/progress packets (`seen_advancements`, `update_advancements`, `select_advancements_tab`) are wired to player NBT in [progression.rs](../pumpkin/src/net/progression.rs). The full vanilla advancement catalog is out of scope.

## Packets

Paths are relative to `pumpkin/src/`. Types live under [server](../pumpkin-protocol/src/server) and [client](../pumpkin-protocol/src/client) protocol modules. [Connection routing](../pumpkin/src/net/mod.rs) and [player dispatch](../pumpkin/src/entity/player.rs) select handlers; much of play gameplay resides in [play.rs](../pumpkin/src/net/packet/play.rs). Outgoing rows show an example call site.

### Serverbound · handshake (1)

| ID | Registry Name | Schema Equivalent | Status | Evidence or Limit |
| --- | --- | --- | --- | --- |
| `0x00` | `intention` | `set_protocol` | Wired | `SHandShake` · `net/mod.rs` |

### Serverbound · status (2)

| ID | Registry Name | Schema Equivalent | Status | Evidence or Limit |
| --- | --- | --- | --- | --- |
| `0x00` | `status_request` | `ping_start` | Wired | `SStatusRequest` · `net/mod.rs` |
| `0x01` | `ping_request` | `ping` | Wired | `SStatusPingRequest` · `net/mod.rs` |

### Serverbound · login (5)

| ID | Registry Name | Schema Equivalent | Status | Evidence or Limit |
| --- | --- | --- | --- | --- |
| `0x00` | `hello` | `login_start` | Wired | `SLoginStart` · `net/mod.rs` |
| `0x01` | `key` | `encryption_begin` | Wired | `SEncryptionResponse` · `net/mod.rs` |
| `0x02` | `custom_query_answer` | `login_plugin_response` | Wired | `Client::query_answer` and Velocity ID matching · `net/session.rs` |
| `0x03` | `login_acknowledged` | · | Wired | `SLoginAcknowledged` · `net/mod.rs` |
| `0x04` | `cookie_response` | · | Wired | `Client::cookie_answer` · `net/session.rs` |

### Serverbound · config (8)

| ID | Registry Name | Schema Equivalent | Status | Evidence or Limit |
| --- | --- | --- | --- | --- |
| `0x00` | `client_information` | `settings` | Wired | Particle preference validated and stored in `PlayerConfig`. |
| `0x01` | `cookie_response` | · | Wired | `Client::cookie_answer` · `net/session.rs` |
| `0x02` | `custom_payload` | · | Wired | `SessionMessage::Payload` · `net/session.rs` |
| `0x03` | `finish_configuration` | · | Wired | `SAcknowledgeFinishConfig` · `net/mod.rs` |
| `0x04` | `keep_alive` | · | Wired | Sends 64-bit ID during config and matches response. |
| `0x05` | `pong` | · | Wired | Validates ID of pending config ping query. |
| `0x06` | `resource_pack` | `resource_pack_receive` | Wired | `SConfigResourcePack` · `net/mod.rs` |
| `0x07` | `select_known_packs` | · | Wired | `SKnownPacks` accepts empty list or offered `minecraft/core/1.21.4` entry. |

### Serverbound · play (62)

| ID | Registry Name | Schema Equivalent | Status | Evidence or Limit |
| --- | --- | --- | --- | --- |
| `0x00` | `accept_teleportation` | `teleport_confirm` | Wired | `SConfirmTeleport` · `entity/player.rs` |
| `0x01` | `block_entity_tag_query` | `query_block_nbt` | Wired | `handle_block_entity_tag_query` · `net/world_admin.rs` — OP level 2, bounds check and `CTagQuery` reply. |
| `0x02` | `bundle_item_selected` | `select_bundle_item` | Wired | `handle_bundle_selection` · `net/extra_play.rs` — Tied to window and revalidated on use. |
| `0x03` | `change_difficulty` | `set_difficulty` | Wired | `handle_change_difficulty` · `net/world_admin.rs` — Lock and OP level 2 difficulty update. |
| `0x04` | `chat_ack` | `message_acknowledgement` | Wired | `handle_chat_ack` · `net/chat.rs` — Validates ack offset via `LastSeenValidator`. |
| `0x05` | `chat_command` | · | Wired | `SChatCommand` · `entity/player.rs` |
| `0x06` | `chat_command_signed` | · | Wired | `handle_signed_command` · `net/extra_play.rs` — Ack chain and RSA-SHA256 argument signature verification. |
| `0x07` | `chat` | `chat_message` | Wired | `handle_chat_message` · `net/packet/play.rs` — Ack chain, RSA-SHA256 verification and `disguised_chat` fallback. |
| `0x08` | `chat_session_update` | · | Wired | `handle_chat_session_update` · `net/chat.rs` — RSA-SHA1 Mojang certificate verification and broadcast. |
| `0x09` | `chunk_batch_received` | · | Wired | `SChunkBatch` · `entity/player.rs` |
| `0x0A` | `client_command` | · | Wired | `handle_client_status` · `net/packet/play.rs` — Respawn and `CAwardStats` reply. |
| `0x0B` | `client_tick_end` | `tick_end` | Wired | `SClientTickEnd` · `entity/player.rs` |
| `0x0C` | `client_information` | `settings` | Wired | Particle preference validated and stored in `PlayerConfig`. |
| `0x0D` | `command_suggestion` | `tab_complete` | Wired | `SCommandSuggestion` · `entity/player.rs` |
| `0x0E` | `configuration_acknowledged` | · | Wired | `Client::acknowledge_configuration` · `net/mod.rs` |
| `0x0F` | `container_button_click` | `enchant_item` | Wired | `SMenuButton` · `entity/player.rs` — Open window, enchant option and reach check. |
| `0x10` | `container_click` | `window_click` | Wired | `handle_click_container` · `net/container.rs` — Server cursor, drags, crafting, special result slots and resync. |
| `0x11` | `container_close` | `close_window` | Wired | `finish_menu` · `net/packet/play.rs` — ID check, cursor and temporary input refunds. |
| `0x12` | `container_slot_state_changed` | `set_slot_state` | Wired | `menu_packet` · `net/menus.rs` — Crafter disabled-slot toggles. |
| `0x13` | `cookie_response` | · | Wired | `Client::cookie_answer` · `net/session.rs` |
| `0x14` | `custom_payload` | · | Wired | `PlayerPluginMessageEvent` · `entity/player.rs` |
| `0x15` | `debug_sample_subscription` | · | Wired | `handle_debug_sample_subscription` · `net/world_admin.rs` — OP level 2 tick-sample subscription. |
| `0x16` | `edit_book` | · | Wired | `edit_book` · `net/menus.rs` — Held writable book, page limits and signing. |
| `0x17` | `entity_tag_query` | `query_entity_nbt` | Wired | `handle_entity_tag_query` · `net/world_admin.rs` — OP level 2 entity/player NBT reply. |
| `0x18` | `interact` | `use_entity` | Wired | `SInteract` · `net/packet/play.rs` — Reach, hand/target checks and spectator camera attach. |
| `0x19` | `jigsaw_generate` | `generate_structure` | Wired | `handle_jigsaw_generate` · `net/world_admin.rs` — OP level 2 + Creative check and final-state transition. |
| `0x1A` | `keep_alive` | · | Wired | `SKeepAlive` · `entity/player.rs` |
| `0x1B` | `lock_difficulty` | · | Wired | `handle_lock_difficulty` · `net/world_admin.rs` — OP level 2 difficulty lock and broadcast. |
| `0x1C` | `move_player_pos` | `position` | Wired | `MovementFlags` stores ground and horizontal-collision bits independently. |
| `0x1D` | `move_player_pos_rot` | `position_look` | Wired | `MovementFlags` stores ground and horizontal-collision bits independently. |
| `0x1E` | `move_player_rot` | `look` | Wired | `MovementFlags` stores ground and horizontal-collision bits independently. |
| `0x1F` | `move_player_status_only` | `flying` | Wired | `MovementFlags` stores ground and horizontal-collision bits independently. |
| `0x20` | `move_vehicle` | `vehicle_move` | Wired | `SVehicleMove` · `entity/riding.rs` — Stepped collision, ground check and vehicle correction. |
| `0x21` | `paddle_boat` | `steer_boat` | Wired | `PlayerBoatPaddleEvent` · `entity/player.rs` |
| `0x22` | `pick_item_from_block` | · | Wired | `handle_pick_item_from_block` · `net/packet/play.rs` — Reach/inventory checks, Creative spawner type. |
| `0x23` | `pick_item_from_entity` | · | Wired | `handle_pick_item_from_entity` · `net/packet/play.rs` — Item frame contents, vehicles and supported entity items. |
| `0x24` | `ping_request` | · | Wired | `SPlayPingRequest` · `entity/player.rs` |
| `0x25` | `place_recipe` | `craft_recipe_request` | Wired | `place_recipe` · `net/recipes.rs` — 2×2 and 3×3 crafting, count check and ghost preview. |
| `0x26` | `player_abilities` | `abilities` | Wired | `SPlayerAbilities` · `entity/player.rs` |
| `0x27` | `player_action` | `block_dig` | Wired | `handle_player_action` · `net/packet/play.rs` — Gamemode, bounds, breakability, break timing and sequence ack. |
| `0x28` | `player_command` | `entity_action` | Wired | `SPlayerCommand` · `net/packet/play.rs` — Sneak, camera exit, sprint, glide and horse jump. |
| `0x29` | `player_input` | · | Wired | `SPlayerInput` · `entity/player.rs` |
| `0x2A` | `player_loaded` | · | Wired | `SPlayerLoaded` · `entity/player.rs` |
| `0x2B` | `pong` | · | Wired | `handle_play_pong` · `net/world_admin.rs` — Matches pending `CPlayPing`, computes RTT, emits `PlayerPongEvent`. |
| `0x2C` | `recipe_book_change_settings` | `recipe_book` | Wired | `send_recipe_settings` · `net/recipes.rs` — Persists four book settings in player NBT. |
| `0x2D` | `recipe_book_seen_recipe` | `displayed_recipe` | Wired | `mark_recipe_seen` · `net/recipes.rs` — First-view tracking and persistence for known visible recipes. |
| `0x2E` | `rename_item` | `name_item` | Wired | `renamed` · `net/menus.rs` — Anvil preview, custom name and level cost. |
| `0x2F` | `resource_pack` | `resource_pack_receive` | Wired | `Client::pack_status` and `PlayerResourcePackStatusEvent` · `net/session.rs` |
| `0x30` | `seen_advancements` | `advancement_tab` | Wired | `handle_seen_advancements` · `net/progression.rs` — Persists open/closed tab in player NBT. |
| `0x31` | `select_trade` | · | Wired | `choose_trade` · `net/menus.rs` — Server-side offer selection and payment check. |
| `0x32` | `set_beacon` | `set_beacon_effect` | Wired | `beacon` · `net/menus.rs` — Pyramid, payment and effect validation. |
| `0x33` | `set_carried_item` | `held_item_slot` | Wired | `SSetHeldItem` · `entity/player.rs` |
| `0x34` | `set_command_block` | `update_command_block` | Wired | `handle_set_command_block` · `net/world_admin.rs` — OP/Creative/bounds check and NBT sync. |
| `0x35` | `set_command_minecart` | `update_command_block_minecart` | Wired | `handle_set_command_minecart` · `net/world_admin.rs` — OP/Creative check and minecart metadata. |
| `0x36` | `set_creative_mode_slot` | `set_creative_slot` | Wired | `SSetCreativeSlot` · `entity/player.rs` |
| `0x37` | `set_jigsaw_block` | `update_jigsaw_block` | Wired | `handle_set_jigsaw_block` · `net/world_admin.rs` — OP/Creative/bounds check and 1.21.4 priority fields. |
| `0x38` | `set_structure_block` | `update_structure_block` | Wired | `handle_set_structure_block` · `net/world_admin.rs` — OP/Creative/bounds check, strict flag and NBT sync. |
| `0x39` | `sign_update` | `update_sign` | Wired | `SUpdateSign` · `entity/player.rs` |
| `0x3A` | `swing` | `arm_animation` | Wired | `SSwingArm` · `entity/player.rs` |
| `0x3B` | `teleport_to_entity` | `spectate` | Wired | `spectator_teleport` · `entity/sync.rs` — Cross-world spectator teleport to target entity/player. |
| `0x3C` | `use_item_on` | `block_place` | Wired | `handle_use_item_on` · `net/packet/play.rs` — Hand, position, reach and stack validation. |
| `0x3D` | `use_item` | · | Wired | `handle_use_item` · `net/packet/play.rs` — Held item, written book and cooldown handling. |

### Clientbound · status (2)

| ID | Registry Name | Schema Equivalent | Status | Evidence or Limit |
| --- | --- | --- | --- | --- |
| `0x00` | `status_response` | `server_info` | Wired | `CStatusResponse` · `server/connection_cache.rs` |
| `0x01` | `pong_response` | `ping` | Wired | `CPingResponse` · `net/packet/status.rs` |

### Clientbound · login (6)

| ID | Registry Name | Schema Equivalent | Status | Evidence or Limit |
| --- | --- | --- | --- | --- |
| `0x00` | `login_disconnect` | `disconnect` | Wired | `CLoginDisconnect` · `net/mod.rs` |
| `0x01` | `hello` | `encryption_begin` | Wired | `CEncryptionRequest` · `server/key_store.rs` |
| `0x02` | `login_finished` | `success` | Wired | `CLoginSuccess` · `net/packet/login.rs` |
| `0x03` | `login_compression` | `compress` | Wired | `CSetCompression` · `net/packet/login.rs` |
| `0x04` | `custom_query` | `login_plugin_request` | Wired | `CLoginPluginRequest` · `net/proxy/velocity.rs` |
| `0x05` | `cookie_request` | · | Wired | `SessionAction::RequestCookie` · `net/session.rs` |

### Clientbound · config (17)

| ID | Registry Name | Schema Equivalent | Status | Evidence or Limit |
| --- | --- | --- | --- | --- |
| `0x00` | `cookie_request` | · | Wired | `SessionAction::RequestCookie` · `net/session.rs` |
| `0x01` | `custom_payload` | · | Wired | `CPluginMessage` · `server/connection_cache.rs` |
| `0x02` | `disconnect` | · | Wired | `CConfigDisconnect` · `net/mod.rs` |
| `0x03` | `finish_configuration` | · | Wired | `CFinishConfig` · `net/packet/config.rs` |
| `0x04` | `keep_alive` | · | Wired | Sends 64-bit ID during config and matches response. |
| `0x05` | `ping` | · | Wired | Sends 32-bit query and measures RTT. |
| `0x06` | `reset_chat` | · | Wired | `CResetChat` · `net/mod.rs` — Resets client chat session on reconfiguration. |
| `0x07` | `registry_data` | · | Wired | `CRegistryData` · `net/packet/config.rs` |
| `0x08` | `resource_pack_pop` | `remove_resource_pack` | Wired | `SessionAction::RemovePack` · `net/session.rs` |
| `0x09` | `resource_pack_push` | `add_resource_pack` | Wired | `CConfigAddResourcePack` · `net/packet/login.rs` |
| `0x0A` | `store_cookie` | · | Wired | `SessionAction::StoreCookie` · `net/session.rs` |
| `0x0B` | `transfer` | · | Wired | `SessionAction::Transfer` · `net/session.rs` |
| `0x0C` | `update_enabled_features` | `feature_flags` | Wired | `CEnabledFeatures` advertises `minecraft:vanilla`. |
| `0x0D` | `update_tags` | `tags` | Wired | `CUpdateTags` · `net/packet/config.rs` |
| `0x0E` | `select_known_packs` | · | Wired | `CKnownPacks` · `net/packet/login.rs` |
| `0x0F` | `custom_report_details` | · | Wired | `SessionAction::ReportDetails` · `net/session.rs` |
| `0x10` | `server_links` | · | Wired | `CConfigServerLinks` · `net/packet/login.rs` |

### Clientbound · play (131)

| ID     | Registry Name                 | Schema Equivalent              | Status | Evidence or Limit                                                                                                                              |
| ------ | ----------------------------- | ------------------------------ | ------ | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| `0x00` | `bundle_delimiter`            | ·                              | Wired  | `CBundleDelimiter` · `net/mod.rs` — Atomic spawn packet bundle (`Client::spawn_bundle`).                                                       |
| `0x01` | `add_entity`                  | `spawn_entity`                 | Wired  | `CSpawnEntity` · `entity/mod.rs`                                                                                                               |
| `0x02` | `add_experience_orb`          | `spawn_entity_experience_orb`  | Wired  | `CSpawnExperienceOrb` · `entity/experience_orb.rs`                                                                                             |
| `0x03` | `animate`                     | `animation`                    | Wired  | `CEntityAnimation` · `net/packet/play.rs`                                                                                                      |
| `0x04` | `award_stats`                 | `statistics`                   | Wired  | `CAwardStats` · `net/progression.rs` — Persistent player NBT statistics reply.                                                                 |
| `0x05` | `block_changed_ack`           | `acknowledge_player_digging`   | Wired  | `CAcknowledgeBlockChange` · `entity/player.rs`                                                                                                 |
| `0x06` | `block_destruction`           | `block_break_animation`        | Wired  | `CSetBlockDestroyStage` · `world/mod.rs`                                                                                                       |
| `0x07` | `block_entity_data`           | `tile_entity_data`             | Wired  | `CBlockEntityData` · `block/fixtures.rs`                                                                                                       |
| `0x08` | `block_event`                 | `block_action`                 | Wired  | `CBlockAction` · `block/fixtures.rs`                                                                                                           |
| `0x09` | `block_update`                | `block_change`                 | Wired  | `CBlockUpdate` · `world/mod.rs`                                                                                                                |
| `0x0A` | `boss_event`                  | `boss_bar`                     | Wired  | `CBossEvent` · `world/bossbar.rs`                                                                                                              |
| `0x0B` | `change_difficulty`           | `difficulty`                   | Wired  | `CChangeDifficulty` — Sends live difficulty on join, `/difficulty` and OP difficulty updates.                                                  |
| `0x0C` | `chunk_batch_finished`        | ·                              | Wired  | `CChunkBatchEnd` · `entity/player.rs`                                                                                                          |
| `0x0D` | `chunk_batch_start`           | ·                              | Wired  | `CChunkBatchStart` · `entity/player.rs`                                                                                                        |
| `0x0E` | `chunks_biomes`               | `chunk_biomes`                 | Wired  | `CChunksBiomes` · `net/world_admin.rs` — Subchunk biome broadcast via `World::set_chunk_biome`.                                                |
| `0x0F` | `clear_titles`                | ·                              | Wired  | `CClearTitle` · `command/commands/title.rs`                                                                                                    |
| `0x10` | `command_suggestions`         | `tab_complete`                 | Wired  | `CCommandSuggestions` · `net/packet/play.rs`                                                                                                   |
| `0x11` | `commands`                    | `declare_commands`             | Wired  | `CCommands` · `command/client_suggestions.rs` — All argument IDs, redirects and safe error handling.                                           |
| `0x12` | `container_close`             | `close_window`                 | Wired  | `CCloseContainer` · `net/container.rs`                                                                                                         |
| `0x13` | `container_set_content`       | `window_items`                 | Wired  | `CSetContainerContent` · `net/container.rs`                                                                                                    |
| `0x14` | `container_set_data`          | `craft_progress_bar`           | Wired  | `CSetContainerProperty` · `entity/enchanting.rs`                                                                                               |
| `0x15` | `container_set_slot`          | `set_slot`                     | Wired  | `CSetContainerSlot` · `entity/use_item.rs`                                                                                                     |
| `0x16` | `cookie_request`              | ·                              | Wired  | `SessionAction::RequestCookie` · `net/session.rs`                                                                                              |
| `0x17` | `cooldown`                    | `set_cooldown`                 | Wired  | `CCooldown` · `net/menus.rs` — Server and client cooldowns for eggs and fire charges.                                                          |
| `0x18` | `custom_chat_completions`     | `chat_suggestions`             | Wired  | `CCustomChatCompletions` · `entity/player.rs` — Add, remove, set and replay on join.                                                           |
| `0x19` | `custom_payload`              | ·                              | Wired  | `SessionAction::Payload` · `net/session.rs`                                                                                                    |
| `0x1A` | `damage_event`                | ·                              | Wired  | `CDamageEvent` · `entity/living.rs`                                                                                                            |
| `0x1B` | `debug_sample`                | ·                              | Wired  | `CDebugSample` · `server/ticker.rs` — Nanosecond tick-time samples to subscribed OPs.                                                          |
| `0x1C` | `delete_chat`                 | `hide_message`                 | Wired  | `CDeleteChat` · `net/chat.rs` — Hide chat messages by cache index or full signature.                                                           |
| `0x1D` | `disconnect`                  | `kick_disconnect`              | Wired  | `CPlayDisconnect` · `entity/player.rs`                                                                                                         |
| `0x1E` | `disguised_chat`              | `profileless_chat`             | Wired  | `CDisguisedChatMessage` · `entity/player.rs`                                                                                                   |
| `0x1F` | `entity_event`                | `entity_status`                | Wired  | `CEntityStatus` · `world/mod.rs`                                                                                                               |
| `0x20` | `entity_position_sync`        | `sync_entity_position`         | Wired  | `CPositionSync` · `entity/sync.rs` — Full position, velocity and rotation sync in spawn bundle.                                                |
| `0x21` | `explode`                     | `explosion`                    | Wired  | `CExplosion` · `world/mod.rs`                                                                                                                  |
| `0x22` | `forget_level_chunk`          | `unload_chunk`                 | Wired  | `CUnloadChunk` · `entity/player.rs`                                                                                                            |
| `0x23` | `game_event`                  | `game_state_change`            | Wired  | `CGameEvent` · `entity/player.rs`                                                                                                              |
| `0x24` | `horse_screen_open`           | `open_horse_window`            | Wired  | `CHorseScreen` · `entity/riding.rs`                                                                                                            |
| `0x25` | `hurt_animation`              | ·                              | Wired  | `CHurtAnimation` · `entity/living.rs`                                                                                                          |
| `0x26` | `initialize_border`           | `initialize_world_border`      | Wired  | `CInitializeWorldBorder` · `world/border.rs`                                                                                                   |
| `0x27` | `keep_alive`                  | ·                              | Wired  | `CKeepAlive` · `entity/player.rs`                                                                                                              |
| `0x28` | `level_chunk_with_light`      | `map_chunk`                    | Wired  | `CChunkData` · `entity/player.rs` — Subchunk biomes, block entities and sky/block light sections.                                              |
| `0x29` | `level_event`                 | `world_event`                  | Wired  | `CWorldEvent` · `block/fixtures.rs`                                                                                                            |
| `0x2A` | `level_particles`             | `world_particles`              | Wired  | `CParticle` · `entity/player.rs`                                                                                                               |
| `0x2B` | `light_update`                | `update_light`                 | Wired  | `CLightUpdate` · `world/mod.rs` — Sent on luminance changes and `World::send_light_update`.                                                    |
| `0x2C` | `login`                       | ·                              | Wired  | `CLogin` · `world/mod.rs`                                                                                                                      |
| `0x2D` | `map_item_data`               | `map`                          | Wired  | `CMapPixels` · `entity/maps.rs` — Multi-decoration list, name component and optional partial/full color patch.                                 |
| `0x2E` | `merchant_offers`             | `trade_list`                   | Wired  | `COffers` · `net/menus.rs` — Villager profession/leveled offers, shared stock validation and pre-payment recheck.                              |
| `0x2F` | `move_entity_pos`             | `rel_entity_move`              | Wired  | `CUpdateEntityPos` · `net/packet/play.rs`                                                                                                      |
| `0x30` | `move_entity_pos_rot`         | `entity_move_look`             | Wired  | `CUpdateEntityPosRot` · `net/packet/play.rs`                                                                                                   |
| `0x31` | `move_minecart_along_track`   | `move_minecart`                | Wired  | `CMinecartSteps` · `entity/riding.rs` — Track step sync when `minecart_improvements` is enabled.                                               |
| `0x32` | `move_entity_rot`             | `entity_look`                  | Wired  | `CUpdateEntityRot` · `entity/mod.rs`                                                                                                           |
| `0x33` | `move_vehicle`                | `vehicle_move`                 | Wired  | `CVehicleCorrection` · `entity/riding.rs` — Vehicle correction on invalid move, cancel or horse jump.                                          |
| `0x34` | `open_book`                   | ·                              | Wired  | `CBook` · `net/packet/play.rs` — Opens written book in the active hand.                                                                        |
| `0x35` | `open_screen`                 | `open_window`                  | Wired  | `COpenScreen` · `net/container.rs`                                                                                                             |
| `0x36` | `open_sign_editor`            | `open_sign_entity`             | Wired  | `COpenSignEditor` · `net/packet/play.rs`                                                                                                       |
| `0x37` | `ping`                        | ·                              | Wired  | `CPlayPing` · `net/world_admin.rs` — `Player::send_play_ping` and join RTT query.                                                              |
| `0x38` | `pong_response`               | `ping_response`                | Wired  | `CPingResponse` · `net/packet/play.rs`                                                                                                         |
| `0x39` | `place_ghost_recipe`          | `craft_recipe_response`        | Wired  | `CGhost` · `net/recipes.rs` — Ghost preview for missing recipe ingredients.                                                                    |
| `0x3A` | `player_abilities`            | `abilities`                    | Wired  | `CPlayerAbilities` · `entity/player.rs`                                                                                                        |
| `0x3B` | `player_chat`                 | ·                              | Wired  | `CPlayerChatMessage` · `net/chat.rs` — Per-recipient signature cache and previous-message chain encoding.                                      |
| `0x3C` | `player_combat_end`           | `end_combat_event`             | Wired  | `CCombatEnd` · `entity/sync.rs` — Combat end on timeout, death or world change.                                                                |
| `0x3D` | `player_combat_enter`         | `enter_combat_event`           | Wired  | `CCombatEnter` · `entity/sync.rs` — Combat enter on attack or combat damage.                                                                   |
| `0x3E` | `player_combat_kill`          | `death_combat_event`           | Wired  | `CCombatDeath` · `entity/player.rs`                                                                                                            |
| `0x3F` | `player_info_remove`          | `player_remove`                | Wired  | `CRemovePlayerInfo` · `world/mod.rs`                                                                                                           |
| `0x40` | `player_info_update`          | `player_info`                  | Wired  | `CPlayerInfoUpdate` · `world/mod.rs` — All 8 action bits (`AddPlayer`, `InitializeChat`, gamemode, listed, latency, display name, order, hat). |
| `0x41` | `player_look_at`              | `face_player`                  | Wired  | `CLookAt` · `entity/sync.rs` — Aligns spectator look when focusing a target entity.                                                            |
| `0x42` | `player_position`             | `position`                     | Wired  | `CPlayerPosition` · `entity/player.rs`                                                                                                         |
| `0x43` | `player_rotation`             | ·                              | Wired  | `CPlayerRotation` · `entity/sync.rs` — Syncs player rotation when resetting spectator camera.                                                  |
| `0x44` | `recipe_book_add`             | ·                              | Wired  | `CRecipes` · `net/recipes.rs` — Crafting catalog on join and visibility updates.                                                               |
| `0x45` | `recipe_book_remove`          | ·                              | Wired  | `CForgetRecipe` · `net/recipes.rs` — Removal via `Player::set_recipe_visible`.                                                                 |
| `0x46` | `recipe_book_settings`        | ·                              | Wired  | `CBookSettings` · `net/recipes.rs` — Eight flags on join and settings update.                                                                  |
| `0x47` | `remove_entities`             | `entity_destroy`               | Wired  | `CRemoveEntities` · `world/mod.rs`                                                                                                             |
| `0x48` | `remove_mob_effect`           | `remove_entity_effect`         | Wired  | `CRemoveMobEffect` · `entity/potions.rs`                                                                                                       |
| `0x49` | `reset_score`                 | ·                              | Wired  | `CResetScore` · `world/scoreboard.rs` — Score removal and broadcast via `Scoreboard::reset_score`.                                             |
| `0x4A` | `resource_pack_pop`           | `remove_resource_pack`         | Wired  | `SessionAction::RemovePack` · `net/session.rs`                                                                                                 |
| `0x4B` | `resource_pack_push`          | `add_resource_pack`            | Wired  | `Client::push_play_pack` · `net/session.rs`                                                                                                    |
| `0x4C` | `respawn`                     | ·                              | Wired  | `CRespawn` · `entity/player.rs`                                                                                                                |
| `0x4D` | `rotate_head`                 | `entity_head_rotation`         | Wired  | `CHeadRot` · `entity/mod.rs`                                                                                                                   |
| `0x4E` | `section_blocks_update`       | `multi_block_change`           | Wired  | `CMultiBlockUpdate` · `world/mod.rs`                                                                                                           |
| `0x4F` | `select_advancements_tab`     | `select_advancement_tab`       | Wired  | `CSelectAdvancementsTab` · `net/progression.rs` — Tab selection and restore on join.                                                           |
| `0x50` | `server_data`                 | ·                              | Wired  | `CServerData` · `server/mod.rs` — MOTD text component and raw PNG favicon on join.                                                             |
| `0x51` | `set_action_bar_text`         | `action_bar`                   | Wired  | `CActionBar` · `entity/player.rs`                                                                                                              |
| `0x52` | `set_border_center`           | `world_border_center`          | Wired  | `CSetBorderCenter` · `world/border.rs`                                                                                                         |
| `0x53` | `set_border_lerp_size`        | `world_border_lerp_size`       | Wired  | `CSetBorderLerpSize` · `world/border.rs`                                                                                                       |
| `0x54` | `set_border_size`             | `world_border_size`            | Wired  | `CSetBorderSize` · `world/border.rs`                                                                                                           |
| `0x55` | `set_border_warning_delay`    | `world_border_warning_delay`   | Wired  | `CSetBorderWarningDelay` · `world/border.rs`                                                                                                   |
| `0x56` | `set_border_warning_distance` | `world_border_warning_reach`   | Wired  | `CSetBorderWarningDistance` · `world/border.rs`                                                                                                |
| `0x57` | `set_camera`                  | `camera`                       | Wired  | `CCamera` · `entity/sync.rs` — Spectator camera attach, tracking and reset on target loss.                                                     |
| `0x58` | `set_chunk_cache_center`      | `update_view_position`         | Wired  | `CCenterChunk` · `world/chunker.rs`                                                                                                            |
| `0x59` | `set_chunk_cache_radius`      | `update_view_distance`         | Wired  | `CChunkRadius` sent on join and when effective view distance changes.                                                                          |
| `0x5A` | `set_cursor_item`             | ·                              | Wired  | `CCursor` · `net/menus.rs` — Server cursor sync after click or cancel.                                                                         |
| `0x5B` | `set_default_spawn_position`  | `spawn_position`               | Wired  | `CSpawnPosition` sends world spawn coordinates and angle.                                                                                      |
| `0x5C` | `set_display_objective`       | `scoreboard_display_objective` | Wired  | `CDisplayObjective` · `world/scoreboard.rs`                                                                                                    |
| `0x5D` | `set_entity_data`             | `entity_metadata`              | Wired  | `CSetEntityMetadata` · `entity/mod.rs`                                                                                                         |
| `0x5E` | `set_entity_link`             | `attach_entity`                | Wired  | `CEntityLink` · `entity/sync.rs` — Leash attach, detach and spawn-bundle sync.                                                                 |
| `0x5F` | `set_entity_motion`           | `entity_velocity`              | Wired  | `CEntityVelocity` · `entity/combat.rs`                                                                                                         |
| `0x60` | `set_equipment`               | `entity_equipment`             | Wired  | `CSetEquipment` · `entity/living.rs`                                                                                                           |
| `0x61` | `set_experience`              | `experience`                   | Wired  | `CSetExperience` · `entity/player.rs`                                                                                                          |
| `0x62` | `set_health`                  | `update_health`                | Wired  | `CSetHealth` · `entity/player.rs`                                                                                                              |
| `0x63` | `set_held_slot`               | `held_item_slot`               | Wired  | `CSetHeldItem` · `entity/player.rs`                                                                                                            |
| `0x64` | `set_objective`               | `scoreboard_objective`         | Wired  | `CUpdateObjectives` · `world/scoreboard.rs`                                                                                                    |
| `0x65` | `set_passengers`              | ·                              | Wired  | `CPassengers` · `entity/riding.rs`                                                                                                             |
| `0x66` | `set_player_inventory`        | ·                              | Wired  | `CInventorySlot` · `net/menus.rs` — Raw inventory index for books and item pick.                                                               |
| `0x67` | `set_player_team`             | `teams`                        | Wired  | `CSetPlayerTeam` · `world/scoreboard.rs` — All 5 team modes, membership and join sync.                                                         |
| `0x68` | `set_score`                   | `scoreboard_score`             | Wired  | `CUpdateScore` · `world/scoreboard.rs`                                                                                                         |
| `0x69` | `set_simulation_distance`     | `simulation_distance`          | Wired  | `CSimulationDistance` sends server simulation distance.                                                                                        |
| `0x6A` | `set_subtitle_text`           | `set_title_subtitle`           | Wired  | `CSubtitle` · `entity/player.rs`                                                                                                               |
| `0x6B` | `set_time`                    | `update_time`                  | Wired  | `CUpdateTime` · `entity/player.rs`                                                                                                             |
| `0x6C` | `set_title_text`              | ·                              | Wired  | `CTitleText` · `entity/player.rs`                                                                                                              |
| `0x6D` | `set_titles_animation`        | `set_title_time`               | Wired  | `CSetTitleAnimation` · `command/commands/title.rs` — `/title <targets> times <fadeIn> <stay> <fadeOut>` and helper.                            |
| `0x6E` | `sound_entity`                | `entity_sound_effect`          | Wired  | `CEntitySoundEffect` · `entity/mod.rs` — Tracked entity sounds (`Entity::play_sound`).                                                         |
| `0x6F` | `sound`                       | `sound_effect`                 | Wired  | `CSoundEffect` · `entity/player.rs`                                                                                                            |
| `0x70` | `start_configuration`         | ·                              | Wired  | `Client::start_configuration` · `net/mod.rs`                                                                                                   |
| `0x71` | `stop_sound`                  | ·                              | Wired  | `CStopSound` · `entity/player.rs`                                                                                                              |
| `0x72` | `store_cookie`                | ·                              | Wired  | `SessionAction::StoreCookie` · `net/session.rs`                                                                                                |
| `0x73` | `system_chat`                 | ·                              | Wired  | `CSystemChatMessage` · `entity/player.rs`                                                                                                      |
| `0x74` | `tab_list`                    | `playerlist_header`            | Wired  | `CTabList` · `world/mod.rs` — World/player TAB header/footer and replay on join.                                                               |
| `0x75` | `tag_query`                   | `nbt_query_response`           | Wired  | `CTagQuery` · `net/world_admin.rs` — Transaction-ID matched block/entity NBT reply.                                                            |
| `0x76` | `take_item_entity`            | `collect`                      | Wired  | `CTakeItemEntity` · `entity/item.rs`                                                                                                           |
| `0x77` | `teleport_entity`             | `entity_teleport`              | Wired  | `CTeleportEntity` · `entity/mod.rs`                                                                                                            |
| `0x78` | `ticking_state`               | `set_ticking_state`            | Wired  | `CTickingState` · `server/mod.rs` — Sync on join and tick rate/freeze changes.                                                                 |
| `0x79` | `ticking_step`                | `step_tick`                    | Wired  | `CTickingStep` · `server/mod.rs` — Step count broadcast and frozen tick stepping.                                                              |
| `0x7A` | `transfer`                    | ·                              | Wired  | `CTransfer` · `command/commands/transfer.rs`                                                                                                   |
| `0x7B` | `update_advancements`         | `advancements`                 | Wired  | `CUpdateAdvancements` · `net/progression.rs` — Root advancement, persistent progress and grant/revoke paths.                                   |
| `0x7C` | `update_attributes`           | `entity_update_attributes`     | Wired  | `CAttributes` · `entity/sync.rs` — Entity `max_health` and player interaction/health attributes.                                               |
| `0x7D` | `update_mob_effect`           | `entity_effect`                | Wired  | `CUpdateMobEffect` · `entity/player.rs`                                                                                                        |
| `0x7E` | `update_recipes`              | `declare_recipes`              | Wired  | `CRecipeInputs` · `net/recipes.rs` — Ingredients for four cooking types; stonecutter list empty.                                               |
| `0x7F` | `update_tags`                 | `tags`                         | Wired  | `CPlayUpdateTags` · `net/world_admin.rs` — Play-stage tag refresh via `Player::send_play_tags`.                                                |
| `0x80` | `projectile_power`            | `set_projectile_power`         | Wired  | `CProjectilePower` · `entity/sync.rs` — Acceleration sync in small fireball spawn bundle.                                                      |
| `0x81` | `custom_report_details`       | ·                              | Wired  | `SessionAction::ReportDetails` · `net/session.rs`                                                                                              |
| `0x82` | `server_links`                | ·                              | Wired  | `Client::send_play_links` · `net/packet/login.rs`                                                                                              |