# Project Memory

Historical phase logs and earlier isolated test measurements are archived in [phase history](docs/phase-history.md). For workflow, review checks, language policy and commit/push rules, follow [GEMINI.md](GEMINI.md).

## Active baseline & constraints

- **Target:** `master` branch of the Pumpkin fork, targeting **Minecraft Java Edition 1.21.4 (protocol 769)**.
- **Protocol coverage:** **234 wired, 0 partial, 0 missing** across all 7 protocol phases (122/122 baseline rows coded). Reference docs: [protocol audit](docs/protocol-1.21.4.md), [packet phases](docs/packet-phases.md), [runtime settings](docs/settings-1.21.4.md).
- **Vanilla delivery status:** Vanilla Phases 1–5 and 7–13 (Skyblock scope) are implemented (Phase 6 Trial Chambers skipped), along with Paper/Purpur-style TOML settings, TPS hot-path optimizations and the Spark-style `/timings` profiler; see [missing-vanilla-1.21.4.md](docs/missing-vanilla-1.21.4.md).
- **Build hygiene:** `cargo check --offline -p pumpkin -j 3` passes with 0 errors and 0 code warnings; the dev profile emits only the pre-existing unused-dependency manifest warning for `tauri-winres` (`pumpkin/Cargo.toml:96`), which the [Windows release build](pumpkin/build.rs) uses to embed the application icon. Report warnings for the build profile actually checked.
- **Testing boundary:** The owner handles all live gameplay and connection testing. Use compilation, formatting and source review only; keep tests, the server and the game stopped unless explicitly requested.
- **Version control hygiene:** Keep runtime worlds, server configuration, build output and local test data outside git.

## Persistence & sidecar files

Include `.pumpkin-checkpoints-v1/`, all world-folder `pumpkin-*.json` sidecars, `level.dat`, `playerdata/` and `region/` together in world backups.

| File / Store | Stored state | Save trigger & notes |
| --- | --- | --- |
| `.pumpkin-checkpoints-v1/` | Dual-slot SHA-256 checkpoint store + atomic `session.json` manifest (Rayon-parallel hashing/copying/verification) | Periodic world checkpoints & clean shutdown; replays committed generation on crash recovery. |
| `level.dat` | World border diameter & remaining transition time, world difficulty (`/difficulty`) | Synced atomic write; remaining border transition resumes on restart. |
| Player NBT | `walkSpeed` (repairs zero written by older builds), recipe book settings + seen/hidden display IDs (`assets/recipes.json` order), `PlayerProgression`, `PumpkinPendingInputs` (cursor & returnable workstation/merchant inputs) | Synced atomic write; fail-closed on unreadable profiles; failed writes retry from memory. |
| `pumpkin-furnaces-v1.json` | Block inventories sidecar: furnaces, smokers, blast furnaces (slots, timers, per-recipe XP counts), chests (including chest pairs), barrels, hoppers, brewing stands, dispensers, droppers, crafters (slots 0–8 + disabled-slot flags), shulker boxes (component 62) | Synced atomic write & checkpointed; one-time Java 1.21.4 Anvil import via `PUMPKIN_IMPORT_VANILLA=1`. |
| `pumpkin-interactive-v1.json` | Interactive devices: hives/bees (full occupant NBT), campfires, conduits, lecterns, decorated pots, brushable blocks, copied block components | Synced atomic write & checkpointed; player-leave checkpoints offloaded via `spawn_blocking`. |
| `pumpkin-signs.json` | Sign text | World sidecar, checkpointed. |
| `pumpkin-mobs-v1.json` | Supported animals, armor stands, vehicles | Synced atomic write & checkpointed. |
| `pumpkin-maps-v1.json` | Map scale, lock state, approximate loaded-chunk colors | World sidecar, checkpointed. |
| `pumpkin-spawners-v1.json` | `BaseSpawner` state (Java 1.21.4 defaults, initial delay 20 ticks) | Synced atomic write & checkpointed. |
| `pumpkin-scoreboard-v1.json` | Scoreboard objectives, display slots, scores, teams | Synced atomic write & checkpointed; replayed on join. |
| `pumpkin-bossbars-v1.json` | Custom bossbars | Synced atomic write & checkpointed. |
| `pumpkin-admin-v1.json` | World admin blocks and biomes | Synced atomic write & checkpointed. |
| `pumpkin-beacons-v1.json` | [Beacon positions and primary and optional secondary effects](pumpkin/src/world/beacons.rs) | Synced atomic write when configured beacons change or are removed. |
| `pumpkin-villagers-v1.json` | [Profession, XP, demand and per-offer use counts](pumpkin/src/entity/mob/villager.rs) by villager UUID | Synced atomic write on trade updates/restocks; fail-closed on unreadable records. Active raids are excluded. |
| `pumpkin-gamerules-v1.json` | [22 boolean and 5 integer rules](pumpkin/src/world/gamerules.rs), including `mobExplosionDropDecay` and `tntExplosionDropDecay` | Synced atomic write & checkpointed. |

## Current architecture & key invariants

### Networking, login & ticking
- **Login tags:** Verify login configuration after registry changes. The 1.21.4 core pack requires item, entity type, enchantment and block tags; status ping alone cannot detect missing tags.
- **Tick scheduling & profiling:** Fixed tick deadlines prevent late wakes from accumulating; a long stall resets the schedule to avoid catch-up bursts. `/tps` reports live tick rates and MSPT; `/timings` (`report`, `entities`, `chunks`, `on`, `off`, `reset`, `save`) provides lock-free 14-phase profiling, 1,200-tick MSPT percentiles (`min/avg/p50/p95/p99/max`), lag spike counters and atomic report export to `timings/`.
- **Player list & info:** Sends game mode before the listed flag. `CPlayerInfoUpdate` implements all 8 Java 1.21.4 actions (`InitializeChat`, `UpdateLatency` on keep-alive RTT, `UpdateDisplayName`, `UpdateListOrder`, `UpdateHat`, etc.). `CServerData` sends MOTD + raw PNG favicon bytes on join.
- **Chat & signatures:** `chat_session_update` verifies Mojang `playerCertificateKeys` (online mode via `api.minecraftservices.com/publickeys`, RSA-PKCS1v15-SHA1). Signed chat and signed command arguments verify RSA-PKCS1v15-SHA256 with per-player `LastSeenValidator` (20-slot) and `SignatureCache` (128-entry). Unverified or offline chat uses `CDisguisedChatMessage`. `CPlayerChatMessage` holds the recipient chat lock across enqueue so cache indices match wire order. `CResetChat` is sent during Play→Config reconfiguration.
- **Plugins & events:** Play packet hooks use the Rust event bus (`Lowest` to `Highest` per phase, preserving ties). Native plugins can append `SessionAction` in blocking `SessionEvent` handlers (match cookies by stage/key, login queries by ID, resource-pack states by UUID; keep payload data out of logs) and call `Player::set_recipe_visible`.

### Chunks, lighting & world physics
- **Chunk storage & packets:** Uses real `Single`/`Indirect`/`Direct` block-state palettes, zero-allocation `SubchunkRef`, O(1) `STATE_LUMINANCE` & packed `STATE_LIGHT_PROPS` (opacity + luminance), shared `World::chunk_packet_cache`, async chunk batch queueing, watched-chunk `flush_block_updates`, single player snapshot in `World::tick`, and dirty-row `MapPatch`. Chunk read failures leave unreadable data on disk (missing/unfinished chunks still generate; damaged files are not repaired).
- **Lighting:** `build_chunk_light_with_neighbors` runs 15-level bucketed 3D BFS sky and block light propagation with **cross-chunk border light bleed** across loaded cardinal neighbors (strictly sorted `(x, z)` chunk read locks, zero-BFS empty-void fast path, empty-section bitmask omission and per-tick batched `CLightUpdate` scoped to players watching modified chunks).
- **Block, fluid & explosion physics:** `FallingBlockEntity` covers sand, red sand, gravel, dragon egg, suspicious sand/gravel, all 16 concrete powders (water hardening) and anvils (fall damage). Scheduled water/lava flow covers downward flow, horizontal spread, Overworld/Nether lava rules, infinite water sources, source-removal draining, cobblestone/obsidian/stone reactions and bucket pour/scoop. Soul sand creates upward bubble columns through water sources and restores water when support is removed. Explosions sample cover before destroying blocks, separate mob griefing from entity damage and consult `mobExplosionDropDecay` (default `true`) and `tntExplosionDropDecay` (default `false`).
- **Block loot & furnaces:** `pumpkin-data/build/block.rs` preserves quantity functions, tool predicates, pool conditions and probability data evaluated in `pumpkin/src/block/mod.rs` (alternatives, state-dependent counts, shears, Silk Touch, Fortune, explosion decay). Furnace family (`pumpkin/src/block/blocks/furnace.rs`) supports top input, side fuel, bottom extraction (output prioritized over empty buckets), per-recipe XP rounding and consistent timer/slot snapshots.
- **Spawn & minecarts:** Spawn selection respects an explicit height when the player fits (default placeholder uses surface). `move_minecart_along_track` is gated by `advanced_config().minecart_improvements` (advertised in `CEnabledFeatures`) and clamps step weight above zero.

### Entities, combat & gameplay rules
- **Entity IDs & spawning:** `CURRENT_ID` starts at 1 (ID 0 is reserved for `set_entity_link` detach). Entity spawn frames send atomically inside `bundle_delimiter` (`Outgoing::Bundle`). `Entity::play_sound` sends `CEntitySoundEffect` (`i64` seed); detonation plays explosion sound before removing the entity.
- **Mob movement, AI & limits:** Ground mobs use gravity, single-chunk-lock zero-alloc `Navigator::move_body` physics, one-block step climbing, retained knockback and separate ground pursuit. Dropped items and XP orbs use gravity/collision without step climbing. Lock-free `AtomicBool` fast flags (`has_effects`, `has_leash`, `has_riders`) keep `tracker::active()` synchronous and skip idle mutex locks. Advanced AI options (3D A* pathfinding, flying/aquatic 3D AI, boss AI, Warden sonic boom, villager professions/5-level trades/restock/curing) are configured under `[mob_ai]` in `config/features.toml`. Player contact pushes are disabled by default; entity tracking uses non-player ranges; chunk mob limits and `[limits]` per-chunk entity/item caps gate new spawns without deleting restored/migrating mobs (`ZOMBIE` default: 100/chunk).
- **Special entities:** Shulkers support shell protection, target tracking, homing projectiles, levitation and relocation. Tamed horses use sneak-interact or mounted inventory (mouse clicks supported). All 20 boat/raft variants and matching Creative mob eggs are supported.
- **Enchanting & repair:** `pumpkin/src/entity/enchanting/repair.rs` computes both preview and transaction for anvils and grindstones under lock. Tools/armor/movement and combat/projectile enchantments are wired across survival, combat and projectile paths (see `docs/missing-vanilla-1.21.4.md` Phase 2 for remaining limits).
- **Death, XP & gamerules:** Death scatters inventory/cursor/XP (honoring `keepInventory`, `showDeathMessages`, Binding Curse and Vanishing Curse). Negative XP additions preserve sign and cannot reduce XP below zero. Enforced gamerules include `doDaylightCycle`, `doWeatherCycle` (inverted flag fixed), `doMobSpawning`, `doTileDrops`, `naturalRegeneration`, `doImmediateRespawn`, `doLimitedCrafting`, `fallDamage`, `fireDamage`, `drowningDamage`, `freezeDamage`, `pvp`, `mobExplosionDropDecay` and `tntExplosionDropDecay`.

### Menus, commands & hardening
- **Menus & interactions:** Validate current window, reach and registry identity before menu actions; return cursor and temporary inputs on close; exclude preview slots from saves, transfers and refunds; preserve item component patches. Crafter disabled-slot flags are shared across viewers, hoppers and comparators. Villager trades revalidate shared stock, price, output and count before payment. `SInteract` validates client load, hand range, finite coordinates and spectator state. Spectator camera resets on sneak/input, target loss, death, gamemode change, world transfer and `request_teleport`. `handle_player_action` validates gamemode, worldborder/Y bounds, Creative sequence ack, unbreakable blocks and survival break timing.
- **OP level 2 commands & editors:** `/timings`, `/enchant`, `/spawnpoint`, `/setworldspawn`, `/fill`, `/spawner give <player> <mob> <count>` (uses item name component to preserve mob on placement), `/scoreboard`, `/team`, `/difficulty`, `/gamerule`, `/title <targets> times <fadeIn> <stay> <fadeOut>`, difficulty updates/locks, NBT tag queries, debug samples, Creative Ctrl+Middle-Click Pick Block NBT copying/placement and admin block editors (also enforce Creative + worldborder/Y checks). Console `say` logs console-originated text.
- **Concurrency & panic hardening:** Release `World::players`, `Server::worlds`, `command_dispatcher` (clone `CommandTree` in `run_prepared`/`suggest`) and RCON `checkpoint_gate` locks before awaiting packet delivery, command execution or socket I/O. Maintain panic/DoS guards across `Player::tick`, loot tables, `World` neighbor/block/explosion/tick paths, redstone/block chunk boundaries, `net/query.rs`, `Anvil` `Compression::Custom`, `PluginManager`, `entity/tracker.rs`, `net/packet/play.rs`, `Entity::read_nbt`, and double-encryption upgrades.

## Out of scope (do not implement)

- **Advancements** (protocol hooks exist for root/NBT sync, but full vanilla advancement catalog is explicitly out of scope).
- **Nether & End dimensions / portals**, **world & structure generation**, **Phase 6 Trial Chambers**, **Village Raids / Raid Omen** and **Phantom mobs / insomnia spawning**.
- **Excluded or removed commands:** `/execute`, `/clone`, `/data`, `/locate`, `/restart`, `/pumpkin`, `/transfer`, `/me`, `/msg`, `/worldborder`, `/item`, `/loot`, `/recipe`, `/spreadplayers`, `/tag`, `/trigger`, `/attribute`, `/ride`, `/tick` and `/random`. See the [default command registry](pumpkin/src/command/commands/mod.rs) and [vanilla scope](docs/missing-vanilla-1.21.4.md).

## Open work & unverified items

- **Live verification backlog:** Protocol phases 2–7, gameplay phases 1–4, vanilla phases 1–5 & 7–13, cross-chunk 3D BFS lighting, crash recovery (`.pumpkin-checkpoints-v1/`), Java 1.21.4 inventory import (`PUMPKIN_IMPORT_VANILLA=1`), Paper/Purpur TOML sections, TPS optimizations and `/timings` have had compilation, formatting and source review only; runtime gameplay, recovery and connection testing remain with the owner.
- **Independent review backlog:** Independent `GPT-6.2-sol` (`xhigh`) reviews remain pending for Phases 11–13, the cross-phase optimization audit, the TOML expansion and `/timings`.
- **Remaining minor technical gaps:**
  - Command storage persistence; full Spigot Java plugin compatibility; exact vanilla bone meal and indirect skylight/weather Frosted Ice math; villager personal gossip discounts; custom entity NBT in dispensed spawn eggs/aquatic buckets.
- **Upstream issue tracking:** Reviewed through page 5 (ended at `#4076`); resume at page 6 and check for pagination changes.

## Verified implementation details

- **Enchantment levels:** The [slot decoder](pumpkin-protocol/src/codec/slot.rs) accepts levels through 255. The [gameplay reader](pumpkin/src/entity/enchanting.rs) caps them at 10. The [anvil](pumpkin/src/entity/enchanting/repair.rs) applies each enchantment's registry maximum.
- **Automatic harvesting:** [AutoPistonConfig](pumpkin-config/src/lib.rs) defaults to disabled, with a 10-tick delay and sticky pistons excluded. The earlier local audit observed harvesting enabled with the same delay.
- **Whitelist:** [Login](pumpkin/src/net/mod.rs) enforces the configured list when enabled. The level 3 `/whitelist` command manages the live list and its section of `config/features.toml`. Reload reads that section again. Existing sessions remain connected.