# Project Memory

## Development workflow

- Work on `master` in the Pumpkin fork. The active base is Minecraft Java Edition 1.21.4, protocol 769.
- Write commit subjects and descriptions in English. Explain what changed and why.
- After each phase is fully implemented, request an independent review with gpt-6.2-sol at xhigh reasoning effort. Report findings as YÜKSEK, ORTA or DÜŞÜK, explain the fixes and disclose any remaining risks.
- Commit each completed phase with an English subject and body, push to origin/master and verify the remote commit ID.
- Keep runtime worlds, server configuration, build output and local test data outside version control.

## Server changes

- The player list sends game mode before the listed flag. The Turkish `/tps` command reports completed ticks over the available portion of each time window.
- Fixed tick deadlines prevent late wakes from accumulating. A long stall resets the schedule to avoid a burst of catch-up ticks.
- Normal furnaces and smokers save their three inventory slots to `pumpkin-furnaces-v1.json` in the world folder on graceful shutdown. Include it in backups. Smelting progress and crash recovery remain open. See Phase 1 for chest persistence.
- Soul sand creates upward bubble columns through water sources. Removing support restores the water.
- Chunk read failures leave unreadable data on disk. Missing and unfinished chunks can still generate. This does not repair damaged files.
- Joining clients receive the current world border diameter and remaining transition time. Spawn selection respects an explicit height when the player fits. The default placeholder uses the surface.
- Zombies use gravity and block collision shapes while idle and during pursuit. They can climb one-block steps. Ground mobs also use this movement solver. Flying and aquatic species still need separate movement work.

## Verification

- Six targeted server tests passed for timing, border transitions, bubbles and zombie collisions. A separate world test passed for chunk generation after read errors.
- A test client observed a zombie land at Y=186, walk off the platform and land at Y=183. The previous build kept it at Y=189.
- Other isolated checks covered player listing, furnace inventory restarts, unreadable region preservation, spawn height and joining during a border transition.

## Entity behavior

- Zombies, husks, zombie villagers and drowned use a shared melee goal. It filters targets by game mode and health, checks line of sight, scales damage by difficulty and waits 20 ticks between attempts.
- Ground mobs retain knockback across ticks. Dropped items and experience orbs use gravity and collision checks without step climbing. Species-specific abilities and aquatic navigation are still incomplete.
- Ten targeted unit tests passed. Isolated Java clients verified repeat damage, upward and horizontal knockback, wall and creative protection, and landings for a cow, pig and skeleton.

## Follow-up checks

- Normal hits on a stationary cow moved it 1.88 blocks by landing in the flat-platform test, down from 2.56. Ground friction is applied on the takeoff tick. This is a local comparison, not a full vanilla parity test.
- Console say and private messages now log console-originated text. Negative XP additions preserve the sign and cannot reduce XP below zero. The XP conversion test covers all complete level boundaries in the signed point range.
- The world border saves to level.dat on graceful shutdown. A restart test confirmed that the remaining transition resumes. Scoreboard, custom bossbar and command storage persistence are still outstanding.
- Reviewed upstream issue pages 1 through 5. Page 5 ended at #4076. Continue with page 6 and check for pagination changes.
- #4137 runs handlers from Lowest to Highest within each phase, preserving ties. #4283 supports all 20 boat and raft variants and matching mob eggs in Creative. Copying block entity data remains open.
- Player abilities now load walkSpeed and repair the zero written by older builds. Protocol tests verified default, zero and custom speeds through reconnects.

## Gameplay update
- Added baseline mob drops and XP, food use, rocket and fishing interactions, selected Java 769 item components, block menus, pressure plates and piston movement.
- The release built and answered the 1.21.4 status request. The user handles gameplay testing. Avoid running gameplay tests unless necessary or requested.
- Check phase notes for menu and entity support. Beacon effects, automated processing, advanced piston behavior and full loot conditions still need work. Verify gameplay before claiming vanilla parity.
- Phase 1 deployed. Sign text is stored in pumpkin-signs.json. Chest pairs and hoppers use the storage sidecar. Gameplay verification remains with the user.
- Phase 2 adds enchanting, brewing, item effects, bundles, smithing and cartography outputs. See the subsequent map update for scale and lock persistence.
- Phase 3 adds fishing, arrows, tridents, animal interaction and armor stands. See the subsequent persistence change for supported animals.

- Phase 4 release built and answered the Java 1.21.4 status request. Gameplay remains unverified.
- Verify login configuration after registry changes. The 1.21.4 core pack needs item, entity type and enchantment tags as well as block tags. Status ping alone cannot detect missing tags.
- Graceful shutdown saves supported animals, stands and vehicles to pumpkin-mobs-v1.json. Back it up with the world. Use sneak-interact or mounted inventory for tamed horses. Horse menus support mouse clicks.
- The storage round trip passed in an isolated world. Shulker box storage uses component 62 and the furnace sidecar. Bone meal and daylight calculations approximate vanilla. Gameplay is unverified.
- Shulkers use shell protection, target tracking, homing projectiles, levitation and relocation. Maps sample loaded chunks with approximate colors. Back up pumpkin-maps-v1.json. Isolated save round trip passed for a shulker and locked map.
- See docs/settings-1.21.4.md for runtime tuning and docs/protocol-1.21.4.md for the 234-entry protocol audit. Play packet hooks use the Rust event bus. Signed command verification and full Spigot compatibility remain incomplete.
- Use the Java 1.21.4 BaseSpawner defaults. The initial delay is 20 ticks. Back up pumpkin-spawners-v1.json with the world. The level-two command /spawner give <player> <mob> <count> uses an item name component to preserve the mob on placement.
- Keep player contact pushes disabled by default. Entity tracking uses non-player ranges. Chunk mob limits gate new spawns without deleting restored or migrating mobs. ZOMBIE defaults to 100 per chunk.
- Use compilation, formatting and source review only. Do not run tests or launch the server. The user handles gameplay testing.
- Track the original 122 incomplete protocol entries in docs/packet-phases.md and maintain current coverage in docs/protocol-1.21.4.md. Phase 1 wires 16 entries for configuration, movement and initial world state. Phase 2 covers sessions, plugin channels, resource packs and configuration transitions. Phase 3 covers inventory, menus, books and recipes. Phase 4 starts with entity tracking, vehicles and camera control.
- Ground pursuit uses forward input, acceleration and walking drag separate from knockback. At 20 TPS, ordinary flat-ground zombie pursuit approaches 2.28 blocks per second in the model. No in-game speed measurement was made.

## Protocol 769 phase 2

- The packet audit now lists 149 wired, 26 partial and 59 missing entries. Keep the original 122-row baseline in docs/packet-phases.md.
- Native plugins can append SessionAction values in blocking SessionEvent handlers. Match cookies by stage and key, login queries by ID and resource-pack states by UUID. Keep payload data out of logs.
- The user handles gameplay and connection tests. Phase 2 has had source review only for runtime behavior.

## Protocol 769 phase 3

- The packet audit lists 175 wired, 16 partial and 43 missing entries. These counts describe source paths. The remaining four phases contain 59 entries.
- Validate the current window and its reach before processing menu actions. On close, return the cursor and temporary inputs. Keep preview slots out of saves and refunds. Preserve item component patches when moving or dropping stacks.
- Player NBT stores the four recipe book settings and the seen and hidden display IDs. IDs refer to the order of assets/recipes.json. Native plugins can call Player::set_recipe_visible to hide or restore an entry.
- The book covers ordinary shaped and shapeless crafting. Trade offers are fixed per menu. Beacon effects apply to the payer for a limited time. Crafter toggles are local to the open menu. See docs/packet-phases.md for remaining gameplay limitations.

## Protocol 769 phase 4

- The packet audit now lists 192 wired, 12 partial and 30 missing entries. The remaining three phases contain 42 entries.
- Entity spawn frames send atomically inside `bundle_delimiter` via `Outgoing::Bundle`. `CURRENT_ID` starts at 1 so entity ID 0 remains reserved for `set_entity_link` detach.
- Spectator camera tracking resets on sneak/input, target loss, death, gamemode change, world transfer and `request_teleport`. `SInteract` validates client load, hand range, finite target coordinates and spectator state before emitting interact events.
- `Entity::play_sound` sends `CEntitySoundEffect` to tracked viewers (`i64` seed). Detonation plays explosion sound before removing the entity so viewers receive it.
- `move_minecart_along_track` is gated behind `advanced_config().minecart_improvements` (advertised in `CEnabledFeatures`) and clamps step weight above zero.
- Phase 4 passed `cargo check --offline -p pumpkin` (with pre-existing crate warnings) and `rustfmt --edition 2024 --check`. Gameplay and connection testing remain with the user.

## Protocol 769 phase 5

- The packet audit now lists 205 wired, 5 partial and 24 missing entries. All 17 clientbound config packets are wired; 29 entries remain across phases 6–7.
- `chat_session_update` verifies Mojang `playerCertificateKeys` (fetched in online mode from `api.minecraftservices.com/publickeys`) using RSA-PKCS1v15-SHA1 over `(uuid || expires_at || public_key_der)`. Signed chat and signed command arguments verify RSA-PKCS1v15-SHA256 against the verified session and per-player `LastSeenValidator` (20-slot ack window) and `SignatureCache` (128-entry cache). Unverified or offline chat uses `CDisguisedChatMessage`.
- `CPlayerChatMessage` fixes `PreviousMessage` wire encoding (no stray boolean before inline 256-byte signatures) and holds the recipient chat lock across enqueue so cache indices match wire order. `CResetChat` is sent during Play→Config reconfiguration.
- `CPlayerInfoUpdate` implements all 8 Java 1.21.4 actions (including `InitializeChat`, `UpdateLatency` on keep-alive RTT, `UpdateDisplayName`, `UpdateListOrder`, `UpdateHat`). `CCommands` removes `unimplemented!` and supports `redirect_node`. `Scoreboard` now tracks objectives, display slots, scores (`CResetScore`), teams (`CSetPlayerTeam` all 5 modes) and replays state + `CTabList` + `CCustomChatCompletions` on join.
- Phase 5 passed `cargo check --offline -p pumpkin` (with pre-existing crate warnings) and `rustfmt --edition 2024 --check`. Gameplay and connection testing remain with the user.

## Protocol 769 phase 6

- The packet audit now lists 227 wired, 1 partial and 6 missing entries. Only phase 7 (7 entries) remains.
- Difficulty updates/locks, NBT tag queries (`block_entity_tag_query` / `entity_tag_query` → `tag_query`), debug sample subscriptions (`debug_sample`) and admin block editors (`set_command_block`, `set_command_minecart`, `set_jigsaw_block`, `jigsaw_generate`, `set_structure_block`) enforce OP level 2 (plus Creative and worldborder/Y checks for block editors).
- `CChunkData` now writes per-subchunk biomes, block entities and computed sky/block light sections; `CChunksBiomes`, `CLightUpdate` (triggered on luminance changes), `CPlayUpdateTags`, `CPlayPing`↔`PLAY_PONG` RTT matching, `CTickingState`/`CTickingStep` and multi-decoration/patch `CMapPixels` are wired.
- `handle_player_action` now validates gamemode, worldborder/Y bounds, Creative sequence ack, unbreakable blocks and survival break timing before breaking blocks.
- Phase 6 passed `cargo check --offline -p pumpkin` (with pre-existing crate warnings) and `rustfmt --edition 2024 --check`. Gameplay and connection testing remain with the user.

## Protocol 769 phase 7

- The packet audit now lists 234 wired, 0 partial and 0 missing entries across all 7 phases (122/122 baseline rows coded).
- `PlayerProgression` stores player statistics (`PumpkinStats`), advancement progress timestamps (`PumpkinAdvancements`) and selected tab (`PumpkinAdvancementTab`) in player NBT and restores them on reconnect.
- `SClientCommand` action 1 responds with `CAwardStats`; `PLAY_SEEN_ADVANCEMENTS` updates the persisted tab; `CUpdateAdvancements` and `CSelectAdvancementsTab` sync on join; `CServerData` sends MOTD + raw PNG favicon bytes on join; `CSetTitleAnimation` is wired into `/title <targets> times <fadeIn> <stay> <fadeOut>`.
- Phase 7 passed `cargo check --offline -p pumpkin` (with pre-existing crate warnings) and `rustfmt --edition 2024 --check`. Gameplay and connection testing remain with the user.

## Audit hardening, optimizations, persistence and commands

- Removed duplicate `pub mod` declarations and duplicate `PLUGIN_MANAGER` static from `pumpkin/src/main.rs`, cutting `cargo check` time roughly in half and eliminating split-static risk.
- Guarded high-risk panic/DoS paths across `Player::tick`, loot tables, `World` neighbor/block/explosion/tick paths, redstone/block chunk boundaries, `net/query.rs`, `Anvil` `Compression::Custom`, `PluginManager`, `entity/tracker.rs`, `net/packet/play.rs`, `Entity::read_nbt`, and double-encryption upgrades; released `World::players` locks before awaiting packet delivery.
- Implemented real `Single`/`Indirect`/`Direct` chunk block-state palettes, zero-allocation `SubchunkRef` reading, O(1) `STATE_LUMINANCE` table, shared `World::chunk_packet_cache`, async chunk batch queueing, watched-chunk `flush_block_updates`, single player snapshot in `World::tick`, and dirty-row `MapPatch` updates. Eliminated all Rust compiler warnings across workspace crates (`tauri-winres` kept for Windows release `build.rs`).
- Added atomic sidecar persistence on graceful shutdown for scoreboard (`pumpkin-scoreboard-v1.json`), custom bossbars (`pumpkin-bossbars-v1.json`, replayed on player join), and world admin blocks/biomes (`pumpkin-admin-v1.json`). Include these files in world backups.
- Added level-two `/scoreboard` (objectives & players) and `/team` (list, add, remove, empty, join, leave, modify) commands backed by `World::scoreboard`. Gameplay verification remains with the user.
- Upgraded chunk lighting (`build_chunk_light`) to 15-level bucketed 3D BFS sky and block light propagation using a packed O(1) `STATE_LIGHT_PROPS` (opacity + luminance) table, empty-section bitmask omission, and per-tick batched `CLightUpdate` delivery scoped to players watching modified chunks. Cross-chunk border light bleed remains out of scope.
- Added level-two `/difficulty` (with `level.dat` persistence and live `World::current_difficulty()` wired into spawners and shulkers) and `/gamerule` (20 bool + 5 int vanilla rules persisted atomically to `pumpkin-gamerules-v1.json`, enforcing `doDaylightCycle`, `doWeatherCycle` including fixing the inverted weather cycle flag, `doMobSpawning`, `doTileDrops`, `naturalRegeneration`, `doImmediateRespawn`, `doLimitedCrafting`, and `fallDamage`/`fireDamage`/`drowningDamage`/`freezeDamage`/`pvp`). Gameplay verification remains with the user.
- Added death inventory/cursor/XP scatter drops (honoring `keepInventory` and `showDeathMessages`), gravity-driven `FallingBlockEntity` physics (sand, red sand, gravel, dragon egg, suspicious sand/gravel, all 16 concrete powders with water hardening, and anvils with fall damage), and scheduled water/lava flow physics (downward flow, horizontal spread, Overworld/Nether lava rules, infinite water source formation, source-removal draining, cobblestone/obsidian/stone reactions, plus world bucket pour/scoop). Gameplay verification remains with the user.
