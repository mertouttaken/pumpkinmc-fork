<div align="center">

# Pumpkin (1.21.4 Skyblock Fork)

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)
![Minecraft Version](https://img.shields.io/badge/Minecraft-1.21.4%20(Protocol%20769)-blue)
![Protocol Coverage](https://img.shields.io/badge/Protocol%20769-234%2F234%20wired-brightgreen)
![Rust Edition](https://img.shields.io/badge/Rust-Edition%202024-orange)
![Vanilla Scope](https://img.shields.io/badge/Skyblock%20Phases-1--5%2C%207--13%20Implemented-success)

</div>

[Pumpkin](https://pumpkinmc.org/) is a Minecraft server built entirely in Rust, focused on high TPS, low memory footprint, multi-core concurrency, and deep configurability. This fork targets **Minecraft Java Edition 1.21.4 (Protocol 769)** for **Skyblock** servers, featuring complete protocol wiring, Phases 1–5 & 7–13 vanilla mechanics, crash-safe SHA-256 world checkpoints, one-time Java 1.21.4 inventory migration, Paper/Purpur-style TOML configuration, TPS hot-path optimizations, and a built-in Spark-style `/timings` profiler.

<div align="center">

![Pumpkin Demo](https://github.com/user-attachments/assets/eb50fd34-8fd4-4ded-8a86-6ab13804f99a)

</div>

> [!IMPORTANT]
> **Verification status:** All implemented crates compile cleanly (`cargo check --offline -p pumpkin -j 3`) with **0 errors and 0 code warnings** (dev profile emits only the pre-existing `tauri-winres` unused-dependency manifest warning used by the Windows release icon build). Live in-game verification and independent review for later phases remain ongoing.

---

## Highlights

- **Full Protocol 769 Coverage:** All **234/234** Java 1.21.4 packet paths wired across Handshake, Status, Login, Configuration, and Play ([protocol-1.21.4.md](docs/protocol-1.21.4.md), [packet-phases.md](docs/packet-phases.md)).
- **Networking, Security & Plugins:** AES-128-CFB8 encryption, Zlib packet compression, Mojang RSA signed chat & command verification, BungeeCord & Velocity proxy forwarding, Query & RCON, Config/Play resource packs, cookies, server links, and a native Rust plugin event bus (`SessionEvent` / `SessionAction` + gameplay hooks).
- **Chunk & Cross-Chunk Lighting Engine:** Real `Single`/`Indirect`/`Direct` block-state palettes, zero-allocation `SubchunkRef`, packed O(1) `STATE_LIGHT_PROPS` (opacity + luminance), configurable `chunk_packet_cache`, and 15-level bucketed 3D BFS sky & block light propagation with **cross-chunk border light bleed** across loaded cardinal neighbors (deadlock-free sorted `(x, z)` chunk locks, zero-BFS fast path for empty void chunks, batched per-tick `CLightUpdate`).
- **High-TPS Hot-Path Optimizations:**
  - Fixed tick deadlines with no catch-up bursts and bounded tick budgets (`chunk_tasks_per_tick`, `hopper`, `chunk_gc`, `entity_activation_range`, `wake_up_inactive`).
  - Lock-free `AtomicBool` fast flags (`has_effects`, `has_leash`, `has_riders`) so `tracker::active()` is 100% synchronous/lock-free and idle mobs skip mutex locks.
  - Zero-allocation, single-chunk-lock `Navigator::move_body` physics (`shapes_scratch` buffer reuse, single chunk read lock on ~99% of entity ticks).
  - Chunk-batched pressure-plate scans (one chunk read lock per touched chunk), pickup-only player collision checks (`ItemEntity` / `ExperienceOrbEntity`), per-tick xorshift64 random ticks, single-snapshot spawner scans, explosion block-resistance caching, and non-loading `loaded_state` checks across passive/projectile/fishing ticks.
  - Multi-core **Rayon** parallel SHA-256 checkpoint hashing/copying/recovery and `tokio::task::spawn_blocking` offloaded saves.
- **Built-In Spark-Style `/timings` Profiler:**
  - Lock-free nanosecond profiling across all **14 `World::tick` phases**, 1,200-tick MSPT percentile ring buffer (`min / avg / p50 / p95 / p99 / max`), `>50ms` / `>100ms` lag spike counters, toggleable batched per-entity-type CPU profiling, top-10 heaviest chunk inspection (with `/tp` coordinates), and atomic full report export to `timings/timings-<timestamp>.txt`.
- **Crash-Safe World Persistence & Java 1.21.4 Import (Phase 8):**
  - Dual-slot `.pumpkin-checkpoints-v1/` checkpointing with atomic `session.json` commits, SHA-256 verification, unchanged-file reuse, and automatic replayable restoration on crash recovery.
  - Synced atomic writes (`write_bytes_atomic`) for `level.dat`, player profiles, Anvil/Linear regions, and all 13 JSON sidecars.
  - Fail-closed corrupted profile/villager protection, failed-write memory retry queues, and `PumpkinPendingInputs` cursor/workstation restoration on rejoin.
  - Opt-in one-time Java 1.21.4 Anvil block inventory & block-entity importer (`PUMPKIN_IMPORT_VANILLA=1`) with original region archiving (`pumpkin-vanilla-1.21.4/`).
- **Paper/Purpur-Style Configuration:** 120+ validated, live-wired settings in `config/features.toml` covering `[gameplay]`, `[blocks]`, `[entities]`, `[combat]`, `[limits]`, `[survival]`, `[mob_ai]`, `[redstone]`, `[world_physics]`, `[hopper]`, `[auto_piston]`, `[spawner]`, `[performance]`, and `[networking]` — all with vanilla-compatible defaults.

---

## Implemented Gameplay Scope (Phases 1–5, 7–14)

| Phase | Area | Key Implemented Mechanics |
| :---: | --- | --- |
| **1** | Furnaces, Explosions & Block Loot | Furnace/Smoker/Blast Furnace family (hopper top/side/bottom rules, bucket remainders, per-recipe XP), unified `PreEntityExplodeEvent`, cover-sampled blast damage/knockback, waterlogged blast resistance, `mobExplosionDropDecay` & `tntExplosionDropDecay`, data-driven block loot (`Silk Touch`, `Fortune`, shears, alternatives). |
| **2 & 10** | Enchantments, Repair, Projectiles & Dispensers | Anvil & Grindstone preview/payment parity, Mending, Frost Walker light/neighbor ice aging, Bane of Arthropods (Slowness IV), Riptide swept collision, Channeling, Multishot/Piercing/Flame/Punch/Infinity, explosive starred Firework Rockets, full Skyblock Dispenser behaviors (armor/horse gear, shearing, fluids, boats/minecarts, shulkers, golem/Wither construction), inline & registry Goat Horns. |
| **3 & 11** | Workstations, Bees, Archaeology & Block Drops | Stonecutter, Loom, 3×3 Crafter (shared disabled slots), Campfire cooking, Conduit, Sponge, Pointed Dripstone, Beehive/Bee Nest full occupant NBT & Silk Touch transport, Copper oxidation/waxing, Decorated Pot dynamic sherds, Brushable block NBT / structure loot tables / gradual dust decay, Lectern, Scaffolding, Lodestone, Painting, `CopyState` & `CopyComponents` block loot. |
| **4** | Combat & Special Items | Directional Shield blocking & Axe disable, Totem of Undying, Mace smash attacks (Density/Breach), Wolf Armor, Spyglass, Chorus Fruit teleport, Tipped Arrows, Brewing Stands. |
| **5, 9 & 12** | Mobs, AI, Rewards & Weather | Bounded 3D A* ground/climbing AI, flying & aquatic 3D steering, Boss AI (Wither, Ender Dragon, Warden Sonic Boom), 13-profession 5-tier Villagers (demand pricing, twice-daily restock, curing, Iron Golem spawning), Looting equipment drop tables & burning cooked meat, open-water/biome Fishing loot tables, 1.21 status effect triggers (`WindCharged`, `Weaving`, `Oozing`, `Infested`), biome-precipitation lightning & mob conversions, Guardian/Elder Guardian two-component beam, End Crystal, Sniffer digging, Allay thrown deliveries & amethyst duplication, Piglin bartering, Charged Creeper heads. |
| **7** | Administration Commands | `/enchant`, `/spawnpoint`, `/setworldspawn`, `/whitelist` (plus `/scoreboard`, `/team`, `/difficulty`, `/gamerule` with 22 bool + 5 int rules, `/spawner`, `/fill`, `/bossbar`, `/title`, `/tps`, `/timings`, and more). |
| **8** | Save Safety & Vanilla Import | Coordinated `.pumpkin-checkpoints-v1/` SHA-256 crash recovery, synced atomic sidecar/profile/region writes, `PumpkinPendingInputs`, opt-in Java 1.21.4 Anvil inventory migration (`PUMPKIN_IMPORT_VANILLA=1`). |
| **13** | Skyblock Engine Polish | Cross-chunk border light bleed (block & sky light), Creative Ctrl+Middle-Click Pick Block NBT copying & round-trip placement (containers with double-chest half-slicing, hives, decorated pots, brushable blocks, spawners), `teleport_world` `CRespawn` parity, configurable Skyblock Heavy Core Breeze drop (`survival.skyblock_heavy_core_breeze_chance`, default `0.075`). |
| **14** | Vanilla Compatibility & Stabilization | Dupe & item-loss hardening (entity-cap refunds across hand/dispenser placements & projectiles, `pumpkin-pending-outputs-v1.json` retry queue, chunk tick snapshots), shulker & brewing-stand hopper routing, ordered multi-chunk grouped block writes (`block_group.rs` for pistons, trees, crops, beds, doors), personal villager cure/trade discounts, shared bone meal & farmland hydration, validated spawn-egg and aquatic-bucket NBT fields, Survival ice-to-water & block-light ice/snow melting with weather/indirect skylight math, combat and enchantment fixes (`Breach`, crits, sprint-reset, Piercing arrow consumption), and fail-closed `command_storage` persistence. |

---

## Intentional Skyblock Scope Exclusions

The following Vanilla systems are **intentionally out of scope** for this Skyblock fork:

- **Nether & End dimensions / portals** and **natural world / structure generation**
- **Phase 6: Trial Chambers** (Trial Spawner, Ominous Trial Spawner, Vault, Ominous Vault, Trial Omen) — *Heavy Core is provided via configurable Breeze drops for Mace crafting*
- **Village Raids** (Raid Omen triggers, waves, raid boss bars, victory rewards — Bad Omen remains an ordinary status effect; villager trading, restocking, curing, and natural Iron Golem spawning remain in scope)
- **Phantom mobs & insomnia spawning** (protocol registry and Phantom Membrane brewing remain available)
- **Full Vanilla Advancements catalog** (protocol & NBT progression hooks exist, full catalog is excluded)
- **20 excluded commands:** `/execute`, `/clone`, `/data`, `/locate`, `/restart`, `/pumpkin`, `/transfer`, `/me`, `/msg`, `/worldborder`, `/item`, `/loot`, `/recipe`, `/spreadplayers`, `/tag`, `/trigger`, `/attribute`, `/ride`, `/tick`, `/random`

---

## Commands Overview

| Permission | Commands |
| :---: | --- |
| **Level 0** | `/help`, `/list`, `/tps` |
| **Level 2** | `/timings` (`report`, `entities`, `chunks`, `on`, `off`, `reset`, `save`), `/enchant`, `/spawnpoint`, `/setworldspawn`, `/spawner`, `/scoreboard`, `/team`, `/difficulty`, `/gamerule`, `/bossbar`, `/fill`, `/setblock`, `/give`, `/clear`, `/effect`, `/experience`, `/gamemode`, `/defaultgamemode`, `/kill`, `/damage`, `/summon`, `/teleport`, `/time`, `/weather`, `/title`, `/particle`, `/playsound`, `/stopsound`, `/say`, `/seed` |
| **Level 3** | `/whitelist`, `/kick`, `/ban`, `/pardon`, `/plugins` — console-only: `/op`, `/deop`, `/banip`, `/banlist`, `/pardonip`, `/plugin` |
| **Level 4** | `/stop` |

---

## Configuration (`config/`)

On first launch, Pumpkin generates two TOML configuration files in `config/` (all fields use `#[serde(default)]` and range validation):

- **`config/configuration.toml`** — server address/port, seed, view/simulation distance, difficulty, default gamemode, online mode & encryption, MOTD, favicon, target TPS, level name.
- **`config/features.toml`** — runtime tuning and Paper/Purpur-style gameplay toggles (including top-level `minecart_improvements`):
  - **`[gameplay]`** — `anvil_max_level_cap`, `anvil_break_chance`, `silk_touch_spawners`, `spawner_break_xp_enabled`, `furnace_cook_speed_multiplier`, `furnace_fuel_duration_multiplier`, `xp_drop_multiplier`, `mending_xp_to_durability_ratio`, `ender_pearl_damage`, `chorus_fruit_teleport_radius`, `lightning_fire_enabled`, `villager_restock_enabled`, `villager_demand_pricing`, `iron_golem_natural_spawning`, `tnt_block_damage`
  - **`[blocks]`** — `creeper_block_damage`, `end_crystal_block_damage`, `copper_oxidation_enabled`, `frosted_ice_melt_enabled`, `sponge_absorption_limit`, `sponge_absorption_radius`, `campfire_cook_time_ticks`, `beehive_max_occupants`, `tnt_fuse_ticks`
  - **`[entities]`** — `mob_natural_equipment_enabled`, `mob_equipment_drop_chance`, `looting_max_level`, `iron_golem_poppy_drop`, `spawner_ignore_light_level`, `spawner_mob_xp_enabled`, `sniffer_dig_cooldown_ticks`, `allay_duplication_cooldown_ticks`, `fishing_min_wait_ticks`, `fishing_max_wait_ticks`
  - **`[combat]`** — `hurt_invulnerability_ticks`, `critical_hit_multiplier`, `shield_disable_ticks`, `sweep_attack_enabled`, `firework_rocket_damage_enabled`, `explosion_knockback_multiplier`
  - **`[limits]`** — `max_entities_per_chunk`, `max_items_per_chunk`, `explosion_max_power`, `chunk_packet_cache_max_entries`
  - **`[survival]`** — hazards, shield blocking, totem rescue, vanilla armor formula, `skyblock_heavy_core_breeze_chance`
  - **`[performance]`**, **`[spawn_limits]`**, **`[ticks_per]`**, **`[hopper]`**, **`[spawner]`**, **`[chunk_mob_limits]`**, **`[auto_piston]`**, **`[mob_ai]`**, **`[redstone]`**, **`[world_physics]`**, **`[entity_tracking_range]`**, **`[entity_activation_range]`**, **`[wake_up_inactive]`**, **`[merge_radius]`**, **`[chunk_gc]`**, **`[chunk]`** (Anvil/Linear & LZ4/ZLib/GZip compression), **`[networking]`** (Mojang auth, Query, RCON, BungeeCord, Velocity, packet compression, LAN broadcast), **`[commands]`**, **`[messages]`**, **`[logging]`**, **`[pvp]`**, **`[whitelist]`**, **`[player_data]`**, **`[resource_pack]`**, **`[server_links]`**
- **Additional runtime files:** `config/ops.json` (operator list) and `timings/` (exported `/timings save` reports).

See [settings-1.21.4.md](docs/settings-1.21.4.md) and [features-example.toml](docs/features-example.toml) for reference.

---

## World Persistence & Backups

All managed files inside the world folder are checkpointed atomically under `.pumpkin-checkpoints-v1/` (`session.json` + alternating SHA-256 slots). **Always keep `.pumpkin-checkpoints-v1/` together with your world folder in backups.**

Managed sidecars alongside `level.dat`, `playerdata/`, and `region/`:
- `pumpkin-furnaces-v1.json` (furnaces, chests/double chests, barrels, hoppers, brewing stands, dispensers, droppers, crafters, shulker boxes)
- `pumpkin-interactive-v1.json` (hives/bees, campfires, conduits, lecterns, decorated pots, brushable blocks, copied block components)
- `pumpkin-pending-outputs-v1.json` (deferred crafter outputs and dispenser/dropper refunds queued at chunk item limits)
- `pumpkin-mobs-v1.json`, `pumpkin-villagers-v1.json`, `pumpkin-spawners-v1.json`
- `pumpkin-beacons-v1.json`, `pumpkin-signs.json`, `pumpkin-maps-v1.json`
- `pumpkin-scoreboard-v1.json`, `pumpkin-bossbars-v1.json`, `pumpkin-gamerules-v1.json`, `pumpkin-admin-v1.json` (admin blocks, command minecarts, chunk biomes, `command_storage`)

### One-Time Java 1.21.4 World Inventory Import
To import existing Java 1.21.4 Anvil container & block-entity inventories on the first launch of a copied world (make a full backup first):

```bash
PUMPKIN_IMPORT_VANILLA=1 cargo run --release -p pumpkin
```

Leave `PUMPKIN_IMPORT_VANILLA` unset for normal operation once `pumpkin-vanilla-1.21.4/committed.json` has been written. New imports retain compatible slots in mixed chests, barrels and placed shulker boxes. Inspect `pumpkin-vanilla-1.21.4/archived-slots.json` for failed item conversions. Keep the original regions and completion receipt together. See the [Java inventory import notes](docs/missing-vanilla-1.21.4.md#one-time-java-inventory-import).

---

## Workspace Architecture

| Crate | Purpose |
| --- | --- |
| `pumpkin` | Main server binary & library (networking, tick loop, gameplay, entities, commands, `/timings`, plugins) |
| `pumpkin-protocol` | Java 1.21.4 (Protocol 769) packet codecs, chunk serialization, cross-chunk 3D BFS light builder |
| `pumpkin-world` | Anvil/Linear chunk storage, palettes, item components, atomic writes & SHA-256 checkpoint recovery |
| `pumpkin-data` | Build-time generated Java 1.21.4 blocks, items, recipes, tags, loot tables, entities, sounds |
| `pumpkin-registry` | Synchronized 1.21.4 registries (biomes & precipitation, dimensions, enchantments, damage types, paintings) |
| `pumpkin-inventory` | Container & workstation inventory state machines |
| `pumpkin-config` | TOML configuration schemas, defaults, and startup validation |
| `pumpkin-util` | Math, bounding boxes, text components, permissions, loot table structures |
| `pumpkin-macros` & `pumpkin-api-macros` | Procedural macros for packet wiring, blocks, and plugin API |

---

## Building & Running

Requires **Rust (Edition 2024)**.

```bash
# Development check
cargo check -p pumpkin

# Optimized release build (LTO + single codegen unit)
cargo build --release -p pumpkin

# Run server
cargo run --release -p pumpkin
```

---

## Documentation

- [Vanilla 1.21.4 Delivery & Phase Backlog (Phases 1–13)](docs/missing-vanilla-1.21.4.md)
- [Protocol 769 Audit (234 packets)](docs/protocol-1.21.4.md)
- [Protocol 769 Implementation Phases](docs/packet-phases.md)
- [Runtime Tuning & Settings](docs/settings-1.21.4.md)
- [Survival & Automation Audit](docs/vanilla-audit-1.21.4.md)
- [Contributing Guidelines](CONTRIBUTING.md)
- Upstream Pumpkin: https://pumpkinmc.org/

## Upstream Credits

Forked from [Pumpkin](https://github.com/Pumpkin-MC/Pumpkin) (MIT License). Upstream community: [Discord](https://discord.gg/wT8XjrjKkf).
