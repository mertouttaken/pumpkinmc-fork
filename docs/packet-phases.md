# Protocol 769 Implementation Plan

| Phase | Scope | Packets |
| --- | --- | --- |
| ✅ 1 | Connection, movement and initial world state | 16 |
| ✅ 2 | Sessions, plugins and resource packs | 21 |
| ✅ 3 | Inventory, menus and recipes | 26 |
| ✅ 4 | Entities, vehicles and camera | 17 |
| ✅ 5 | Chat, TAB list and scoreboard | 13 |
| ✅ 6 | World, administration and diagnostics | 22 |
| ✅ 7 | Statistics and advancements | 7 |

The initial baseline consists of 75 missing and 47 partial entries from the [packet audit](protocol-1.21.4.md). Packets are counted separately by direction and stage. Closing an entry requires encoding or decoding, a real send or receive path and the necessary state checks. Compilation does not replace in-game verification.

## For the Next Developer

Minecraft Java 1.21.4, protocol 769, branch `master`. All seven phases (122 baseline entries, 234/234 packets total) are coded. No missing or partial entries remain.

**Next step** — Live gameplay and connection tests will be run by the owner; scope limits for each phase are listed below.

Keep the baseline column intact and report compilation, connection checks and in-game verification separately. The owner handles in-game testing. See [memory.md](../memory.md) and [GEMINI.md](../GEMINI.md) for workflow rules.

**Archive note** — The *"Scope limits"* and *"Verification"* notes under each phase below reflect the state at the time that protocol phase finished (for example, persistent crafter slots, dynamic difficulty, 5-level villager trading and zero compiler warnings were completed in later updates). Refer to [memory.md](../memory.md) and [missing-vanilla-1.21.4.md](missing-vanilla-1.21.4.md) for current gameplay status.

## Phase 1 · Connection, Movement and Initial World State (16)

Configuration queries must match one-time IDs. The offered core pack must be verified, player preferences preserved and initial world state sent on join. Both movement flags must be handled independently.

| Direction | Stage | ID | Packet | Baseline | Status |
| --- | --- | --- | --- | --- | --- |
| Serverbound | config | `0x00` | `client_information` | Partial | Coded |
| Serverbound | config | `0x04` | `keep_alive` | Missing | Coded |
| Serverbound | config | `0x05` | `pong` | Missing | Coded |
| Serverbound | config | `0x07` | `select_known_packs` | Partial | Coded |
| Serverbound | play | `0x0C` | `client_information` | Partial | Coded |
| Serverbound | play | `0x1C` | `move_player_pos` | Partial | Coded |
| Serverbound | play | `0x1D` | `move_player_pos_rot` | Partial | Coded |
| Serverbound | play | `0x1E` | `move_player_rot` | Partial | Coded |
| Serverbound | play | `0x1F` | `move_player_status_only` | Partial | Coded |
| Clientbound | config | `0x04` | `keep_alive` | Missing | Coded |
| Clientbound | config | `0x05` | `ping` | Missing | Coded |
| Clientbound | config | `0x0C` | `update_enabled_features` | Missing | Coded |
| Clientbound | play | `0x0B` | `change_difficulty` | Partial | Coded |
| Clientbound | play | `0x59` | `set_chunk_cache_radius` | Missing | Coded |
| Clientbound | play | `0x5B` | `set_default_spawn_position` | Missing | Coded |
| Clientbound | play | `0x69` | `set_simulation_distance` | Missing | Coded |

**Check result** — Release build and connection check against a temporary 1.21.4 server passed. The test client answered config queries and verified feature flags and tags. During play, it read view distance, simulation distance, difficulty and spawn position packets. In-game behavior of the four movement packets and mob speed were not measured.

## Phase 2 · Sessions, Plugins and Resource Packs (21)

Correlate cookie requests by stage and key first, then wire plugin payloads, resource-pack UUID/state transitions, reconfiguration and server transfers. Keep client payload contents out of logs.

| Direction | Stage | ID | Packet | Baseline | Status |
| --- | --- | --- | --- | --- | --- |
| Serverbound | login | `0x02` | `custom_query_answer` | Partial | Coded |
| Serverbound | login | `0x04` | `cookie_response` | Partial | Coded |
| Serverbound | config | `0x01` | `cookie_response` | Partial | Coded |
| Serverbound | config | `0x02` | `custom_payload` | Partial | Coded |
| Serverbound | play | `0x0E` | `configuration_acknowledged` | Missing | Coded |
| Serverbound | play | `0x13` | `cookie_response` | Partial | Coded |
| Serverbound | play | `0x2F` | `resource_pack` | Partial | Coded |
| Clientbound | login | `0x05` | `cookie_request` | Partial | Coded |
| Clientbound | config | `0x00` | `cookie_request` | Partial | Coded |
| Clientbound | config | `0x08` | `resource_pack_pop` | Missing | Coded |
| Clientbound | config | `0x0A` | `store_cookie` | Partial | Coded |
| Clientbound | config | `0x0B` | `transfer` | Partial | Coded |
| Clientbound | config | `0x0F` | `custom_report_details` | Missing | Coded |
| Clientbound | play | `0x16` | `cookie_request` | Partial | Coded |
| Clientbound | play | `0x19` | `custom_payload` | Missing | Coded |
| Clientbound | play | `0x4A` | `resource_pack_pop` | Missing | Coded |
| Clientbound | play | `0x4B` | `resource_pack_push` | Missing | Coded |
| Clientbound | play | `0x70` | `start_configuration` | Missing | Coded |
| Clientbound | play | `0x72` | `store_cookie` | Partial | Coded |
| Clientbound | play | `0x81` | `custom_report_details` | Missing | Coded |
| Clientbound | play | `0x82` | `server_links` | Partial | Coded |

**Usage** — Rust plugins can append requests to `actions` in a blocking [SessionEvent](../pumpkin/src/net/session.rs) handler during login and config. During play, use `Client::play_action`, `push_play_pack` and `start_configuration`. Server links are sent on join when enabled. Cookie size limit is 5120 bytes. Reconfiguration waits for pending cookie and resource-pack operations.

**Verification** — `cargo check --offline -p pumpkin` completed with warnings; `rustfmt --check` passed on changed Rust files. No tests run; connection and gameplay testing belong to the owner.

## Phase 3 · Inventory, Menus and Recipes (26)

26 packet paths wired for window IDs, cursor state, server-authoritative inventory, books, workstations and recipes. Code coverage is tracked separately from gameplay parity.

| Direction | Stage | ID | Packet | Baseline | Status |
| --- | --- | --- | --- | --- | --- |
| Serverbound | play | `0x02` | `bundle_item_selected` | Partial | Coded |
| Serverbound | play | `0x0F` | `container_button_click` | Partial | Coded |
| Serverbound | play | `0x10` | `container_click` | Partial | Coded |
| Serverbound | play | `0x11` | `container_close` | Partial | Coded |
| Serverbound | play | `0x12` | `container_slot_state_changed` | Missing | Coded |
| Serverbound | play | `0x16` | `edit_book` | Missing | Coded |
| Serverbound | play | `0x22` | `pick_item_from_block` | Partial | Coded |
| Serverbound | play | `0x23` | `pick_item_from_entity` | Partial | Coded |
| Serverbound | play | `0x25` | `place_recipe` | Missing | Coded |
| Serverbound | play | `0x2C` | `recipe_book_change_settings` | Partial | Coded |
| Serverbound | play | `0x2D` | `recipe_book_seen_recipe` | Partial | Coded |
| Serverbound | play | `0x2E` | `rename_item` | Missing | Coded |
| Serverbound | play | `0x31` | `select_trade` | Missing | Coded |
| Serverbound | play | `0x32` | `set_beacon` | Missing | Coded |
| Serverbound | play | `0x3C` | `use_item_on` | Partial | Coded |
| Serverbound | play | `0x3D` | `use_item` | Partial | Coded |
| Clientbound | play | `0x17` | `cooldown` | Missing | Coded |
| Clientbound | play | `0x2E` | `merchant_offers` | Missing | Coded |
| Clientbound | play | `0x34` | `open_book` | Missing | Coded |
| Clientbound | play | `0x39` | `place_ghost_recipe` | Missing | Coded |
| Clientbound | play | `0x44` | `recipe_book_add` | Missing | Coded |
| Clientbound | play | `0x45` | `recipe_book_remove` | Missing | Coded |
| Clientbound | play | `0x46` | `recipe_book_settings` | Missing | Coded |
| Clientbound | play | `0x5A` | `set_cursor_item` | Missing | Coded |
| Clientbound | play | `0x66` | `set_player_inventory` | Missing | Coded |
| Clientbound | play | `0x7E` | `update_recipes` | Missing | Coded |

[Menu handling](../pumpkin/src/net/menus.rs) and the [recipe book](../pumpkin/src/net/recipes.rs) use server data. Player settings, seen recipes and plugin-hidden recipes are stored in player NBT. Recipe IDs follow repository recipe order.

**Scope limits (at Phase 3 completion)** — Recipe book covers ordinary shaped and shapeless recipes. Custom-component outputs, stonecutter catalog and furnace auto-placement are excluded. Merchants used two fixed offers; anvils supported renaming; beacons applied a timed effect to the payer; persistent AoE, crafter redstone automation and persistent crafter slots were pending.

**Verification** — `cargo check --offline -p pumpkin` completed with warnings; `rustfmt --check` passed on changed Rust files. No tests run; connection and gameplay verification belong to the owner.

## Phase 4 · Entities, Vehicles and Camera (17)

Wire movement, vehicle position and spectator camera tracking first (returning camera to player on target loss), then sync entity attributes, sounds, links and combat state.

| Direction | Stage | ID | Packet | Baseline | Status |
| --- | --- | --- | --- | --- | --- |
| Serverbound | play | `0x18` | `interact` | Partial | Coded |
| Serverbound | play | `0x20` | `move_vehicle` | Partial | Coded |
| Serverbound | play | `0x28` | `player_command` | Partial | Coded |
| Serverbound | play | `0x3B` | `teleport_to_entity` | Missing | Coded |
| Clientbound | play | `0x00` | `bundle_delimiter` | Missing | Coded |
| Clientbound | play | `0x20` | `entity_position_sync` | Missing | Coded |
| Clientbound | play | `0x31` | `move_minecart_along_track` | Missing | Coded |
| Clientbound | play | `0x33` | `move_vehicle` | Missing | Coded |
| Clientbound | play | `0x3C` | `player_combat_end` | Missing | Coded |
| Clientbound | play | `0x3D` | `player_combat_enter` | Missing | Coded |
| Clientbound | play | `0x41` | `player_look_at` | Missing | Coded |
| Clientbound | play | `0x43` | `player_rotation` | Missing | Coded |
| Clientbound | play | `0x57` | `set_camera` | Missing | Coded |
| Clientbound | play | `0x5E` | `set_entity_link` | Missing | Coded |
| Clientbound | play | `0x6E` | `sound_entity` | Partial | Coded |
| Clientbound | play | `0x7C` | `update_attributes` | Missing | Coded |
| Clientbound | play | `0x80` | `projectile_power` | Missing | Coded |

17 packet paths wired via [entity sync](../pumpkin/src/entity/sync.rs), [vehicle movement](../pumpkin/src/entity/riding.rs) and [tracking packets](../pumpkin-protocol/src/client/play/tracking.rs). Spawn packets send atomically inside `bundle_delimiter`.

**Scope limits (at Phase 4 completion)** — Spectator camera resets on target death, disconnect, gamemode change or teleport. Leash links are tracked at runtime, not persisted. `move_minecart_along_track` sends when `minecart_improvements` is enabled. Attribute sync covers `max_health` for living entities and `block_interaction_range` + `max_health` for players.

**Verification** — `cargo check --offline -p pumpkin` passed with pre-existing crate warnings; `rustfmt --edition 2024 --check` passed. No tests run; connection and gameplay verification belong to the owner.

## Phase 5 · Chat, Player List and Scoreboard (13)

Complete profile and chat session verification first—never advertise secure chat without verified certificate chains and signatures—then wire commands, teams, scores and player info updates.

| Direction | Stage | ID | Packet | Baseline | Status |
| --- | --- | --- | --- | --- | --- |
| Serverbound | play | `0x04` | `chat_ack` | Missing | Coded |
| Serverbound | play | `0x06` | `chat_command_signed` | Partial | Coded |
| Serverbound | play | `0x07` | `chat` | Partial | Coded |
| Serverbound | play | `0x08` | `chat_session_update` | Missing | Coded |
| Clientbound | config | `0x06` | `reset_chat` | Missing | Coded |
| Clientbound | play | `0x11` | `commands` | Partial | Coded |
| Clientbound | play | `0x18` | `custom_chat_completions` | Missing | Coded |
| Clientbound | play | `0x1C` | `delete_chat` | Missing | Coded |
| Clientbound | play | `0x3B` | `player_chat` | Partial | Coded |
| Clientbound | play | `0x40` | `player_info_update` | Partial | Coded |
| Clientbound | play | `0x49` | `reset_score` | Partial | Coded |
| Clientbound | play | `0x67` | `set_player_team` | Partial | Coded |
| Clientbound | play | `0x74` | `tab_list` | Missing | Coded |

13 packet paths wired via [chat verification](../pumpkin/src/net/chat.rs), [scoreboard](../pumpkin/src/world/scoreboard.rs) and [chat/TAB packets](../pumpkin-protocol/src/client/play/chat.rs). `chat_session_update` performs RSA-SHA1 verification against Mojang `playerCertificateKeys` in online mode; unverified signatures are never relayed as secure chat and unsigned/offline messages use `disguised_chat`.

**Scope limits** — Secure chat certificate verification requires `online_mode` and access to `api.minecraftservices.com/publickeys`. Scoreboard objectives, display slots, scores and teams persist in `pumpkin-scoreboard-v1.json`; `/scoreboard` and `/team` (OP level 2) are active.

**Verification** — `cargo check --offline -p pumpkin` passed with pre-existing crate warnings; `rustfmt --edition 2024 --check` passed. No tests run; connection and gameplay verification belong to the owner.

## Phase 6 · World, Administration and Diagnostics (22)

Enforce OP permissions and worldborder bounds first, match query transaction IDs, then handle chunk light, biomes, block entities, admin blocks and tick state transitions.

| Direction | Stage | ID | Packet | Baseline | Status |
| --- | --- | --- | --- | --- | --- |
| Serverbound | play | `0x01` | `block_entity_tag_query` | Missing | Coded |
| Serverbound | play | `0x03` | `change_difficulty` | Missing | Coded |
| Serverbound | play | `0x15` | `debug_sample_subscription` | Missing | Coded |
| Serverbound | play | `0x17` | `entity_tag_query` | Missing | Coded |
| Serverbound | play | `0x19` | `jigsaw_generate` | Missing | Coded |
| Serverbound | play | `0x1B` | `lock_difficulty` | Missing | Coded |
| Serverbound | play | `0x27` | `player_action` | Partial | Coded |
| Serverbound | play | `0x2B` | `pong` | Partial | Coded |
| Serverbound | play | `0x34` | `set_command_block` | Missing | Coded |
| Serverbound | play | `0x35` | `set_command_minecart` | Missing | Coded |
| Serverbound | play | `0x37` | `set_jigsaw_block` | Missing | Coded |
| Serverbound | play | `0x38` | `set_structure_block` | Missing | Coded |
| Clientbound | play | `0x0E` | `chunks_biomes` | Missing | Coded |
| Clientbound | play | `0x1B` | `debug_sample` | Missing | Coded |
| Clientbound | play | `0x28` | `level_chunk_with_light` | Partial | Coded |
| Clientbound | play | `0x2B` | `light_update` | Missing | Coded |
| Clientbound | play | `0x2D` | `map_item_data` | Partial | Coded |
| Clientbound | play | `0x37` | `ping` | Missing | Coded |
| Clientbound | play | `0x75` | `tag_query` | Missing | Coded |
| Clientbound | play | `0x78` | `ticking_state` | Missing | Coded |
| Clientbound | play | `0x79` | `ticking_step` | Missing | Coded |
| Clientbound | play | `0x7F` | `update_tags` | Missing | Coded |

22 packet paths wired via [world/admin handlers](../pumpkin/src/net/world_admin.rs), [chunk/light packets](../pumpkin-protocol/src/client/play/chunk_data.rs) and [admin packets](../pumpkin-protocol/src/client/play/world_admin.rs). Admin blocks, NBT queries, difficulty and debug subscriptions enforce OP level 2 and worldborder bounds.

**Scope limits** — Admin block NBT data (command, jigsaw, structure, command minecart) and custom chunk biomes persist in `pumpkin-admin-v1.json`. Lighting runs full in-chunk 3D BFS sky/block propagation (opacity/luminance tables) and broadcasts batched `CLightUpdate` per tick to watching players; cross-chunk border light bleed is out of scope. Structure/jigsaw template generation and automatic redstone command-block execution can be extended separately.

**Verification** — `cargo check --offline -p pumpkin` passed with pre-existing crate warnings; `rustfmt --edition 2024 --check` passed. No tests run; connection and gameplay verification belong to the owner.

## Phase 7 · Progression, Statistics and UI (7)

Bind statistics and advancements to player data so state survives reconnects, then wire title animation timings and server metadata.

| Direction | Stage | ID | Packet | Baseline | Status |
| --- | --- | --- | --- | --- | --- |
| Serverbound | play | `0x0A` | `client_command` | Partial | Coded |
| Serverbound | play | `0x30` | `seen_advancements` | Missing | Coded |
| Clientbound | play | `0x04` | `award_stats` | Missing | Coded |
| Clientbound | play | `0x4F` | `select_advancements_tab` | Missing | Coded |
| Clientbound | play | `0x50` | `server_data` | Missing | Coded |
| Clientbound | play | `0x6D` | `set_titles_animation` | Missing | Coded |
| Clientbound | play | `0x7B` | `update_advancements` | Missing | Coded |

The final 7 packet paths are wired via [progression](../pumpkin/src/net/progression.rs), [progression packets](../pumpkin-protocol/src/client/play/progression.rs), [connection cache](../pumpkin/src/server/connection_cache.rs) and [`/title`](../pumpkin/src/command/commands/title.rs). Statistics (`PumpkinStats`), advancement timestamps (`PumpkinAdvancements`) and selected tab (`PumpkinAdvancementTab`) persist in player NBT and restore on reconnect.

**Scope limits** — The default advancement tree auto-grants the root advancement (`minecraft:story/root`); the full vanilla advancement catalog is out of scope, and additional statistic triggers can be extended via plugins or future updates.

**Verification** — `cargo check --offline -p pumpkin` passed with pre-existing crate warnings; `rustfmt --edition 2024 --check` passed. No tests run; connection and gameplay verification belong to the owner.