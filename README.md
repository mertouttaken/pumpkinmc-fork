<div align="center">

# Pumpkin (1.21.4 Fork)

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)
![Current version](https://img.shields.io/badge/Minecraft-1.21.4%20(Protocol%20769)-blue)
![Protocol Coverage](https://img.shields.io/badge/Protocol%20769-234%2F234%20wired-brightgreen)

</div>

[Pumpkin](https://pumpkinmc.org/) is a Minecraft server built entirely in Rust, offering a fast, efficient,
and customizable experience. This fork targets **Minecraft Java Edition 1.21.4 (Protocol 769)** with full packet coverage, performance optimizations, sidecar world persistence, and vanilla gameplay mechanics.

<div align="center">

![gif](https://github.com/user-attachments/assets/eb50fd34-8fd4-4ded-8a86-6ab13804f99a)

</div>

## Fork Highlights (1.21.4 · Protocol 769)

- **Full Protocol 769 Coverage:** All **234/234** Java 1.21.4 packet paths wired across Handshake, Status, Login, Configuration, and Play ([protocol-1.21.4.md](docs/protocol-1.21.4.md), [packet-phases.md](docs/packet-phases.md)).
- **Chunk & Lighting Engine:** Real `Single`/`Indirect`/`Direct` paletted block-state compression, zero-allocation subchunk borrowing, shared per-chunk serialized packet cache, O(1) packed opacity/luminance lookup table, and 15-level bucketed 3D BFS sky & block light propagation with batched per-tick `CLightUpdate`.
- **Core Gameplay & Physics:** Water & lava flow physics (waterfalls, horizontal spread, Overworld/Nether lava rules, infinite water sources, draining, cobblestone/obsidian/stone reactions, world bucket pour/scoop), falling blocks (sand, gravel, concrete powder hardening, anvils with fall damage), death inventory & XP scatter drops (`keepInventory`, `showDeathMessages`), workstations, menus, recipes, and maps (`MapPatch` dirty-row updates).
- **Commands & World Rules:** Level-two `/scoreboard`, `/team`, `/difficulty`, `/gamerule` (20 bool + 5 int vanilla rules with live gameplay hooks), `/title times`, `/bossbar`, `/spawner`, `/tps`, and more.
- **Atomic Sidecar Persistence:** Graceful shutdown saves `pumpkin-scoreboard-v1.json`, `pumpkin-bossbars-v1.json`, `pumpkin-admin-v1.json`, `pumpkin-gamerules-v1.json`, `pumpkin-maps-v1.json`, `pumpkin-spawners-v1.json`, `pumpkin-furnaces-v1.json`, `pumpkin-signs.json`, and `pumpkin-mobs-v1.json`, plus `level.dat` difficulty and world border state.
- **Hardening & Performance:** Single lib/bin compilation, 0 Rust compiler warnings across workspace crates, hardened panic/DoS guards across world/redstone/network paths, and configurable runtime tuning ([settings-1.21.4.md](docs/settings-1.21.4.md)).

> [!IMPORTANT]
> This fork is under active development. Protocol wiring and core features compile cleanly with 0 Rust warnings; full live Java 1.21.4 gameplay verification is ongoing.

## Goals

- **Performance**: Leveraging multi-threading, zero-copy caching, and bounded tick budgets for high TPS.
- **Compatibility**: Targets Minecraft Java Edition 1.21.4 (Protocol 769) while adhering to Vanilla mechanics.
- **Security**: Hardened packet decoding, Mojang signed chat verification, permission checks, and panic-resistant handlers.
- **Flexibility**: Highly configurable via `config/configuration.toml` and `config/features.toml`.
- **Extensibility**: Native Rust plugin event bus for gameplay, session, and network hooks.

## Features

- [x] Configuration (TOML — `configuration.toml`, `features.toml`)
- [x] Server Status/Ping & Favicon (`CServerData`)
- Networking
  - [x] Encryption (AES-128-CFB8)
  - [x] Packet Compression (Zlib)
  - [x] Signed Chat & Mojang Session Key Verification
- Player Configuration
  - [x] Registries (biomes, paintings, dimensions, damage types, tags)
  - [x] Server Brand & Server Links
  - [x] Resource Packs (Config & Play push/pop)
  - [x] Cookies & Reconfiguration / Server Transfer
- World
  - [x] World Joining & Spawn Selection
  - [x] Player Tab-list (header/footer, latency, display name, order, hat)
  - [x] Scoreboard & Teams (persisted + `/scoreboard`, `/team`)
  - [x] World Loading & Saving (Anvil, Linear, JSON sidecars)
  - [x] World Time, Weather & GameRules (`doDaylightCycle`, `doWeatherCycle`, `/gamerule`, `/difficulty`)
  - [x] World Borders (persisted transitions)
  - [x] 3D BFS Lighting (Sky & Block light, chunk-scoped)
  - [x] Entity Spawning & Spawners
  - [x] Item Drops & Death Inventory/XP Drops (`keepInventory`)
  - [x] Bossbars (persisted & replayed on join)
  - [x] TNT & Explosions
  - [x] Chunk Loading, Generation & Saving (Anvil, Linear)
  - [x] Redstone (wire, turbo, repeater, torch, lever, buttons, plates, observer, piston)
  - [x] Liquid Physics (Water & Lava flow, draining, infinite water, stone/cobble/obsidian, buckets)
  - [x] Falling Blocks (Sand, Gravel, Concrete Powder hardening, Anvils with fall damage)
  - [x] Biomes (per-subchunk)
  - [ ] Full Vanilla Vegetation & Structures
- Player
  - [x] Skins & Client Brand
  - [x] Teleport, Movement & Vehicles
  - [x] Animation & Spectator Camera
  - [x] Inventory, Off-Hand, Menus, Recipe Book & Workstations
  - [x] Combat, Projectiles & Fishing
  - [x] Experience & Hunger
  - [x] Eating & Potions
  - [x] Advancements & Statistics (NBT-persisted)
- Entities
  - [x] Non-Living (Items, XP Orbs, TNT, Falling Blocks, Minecarts, Boats, Projectiles)
  - [x] Entity Effects & Attributes
  - [x] Players
  - [x] Mobs & Animals (W.I.P — ground physics, melee, shulkers, persistence)
  - [x] Entity AI (W.I.P)
  - [x] Entity Saving (animals, armor stands, vehicles)
  - [ ] Advanced Pathfinding (A*, flying & aquatic mobs)
  - [ ] Bosses (Ender Dragon, Wither, Warden)
  - [ ] Full Villager AI & Raids
  - [ ] Mobs Inventory
- Server
  - [x] Native Rust Plugins (W.I.P)
  - [x] Query & RCON
  - [x] Containers & Storage (Chests, Hoppers, Furnaces, Shulker Boxes)
  - [x] Particles & Sounds
  - [x] Chat, Commands & Permissions
  - [x] Translations
- Proxy
  - [x] BungeeCord
  - [x] Velocity

## Documentation

- [Protocol 769 Audit (234 packets)](docs/protocol-1.21.4.md)
- [Protocol 769 Implementation Phases](docs/packet-phases.md)
- [Runtime Tuning & Settings](docs/settings-1.21.4.md)
- Upstream Pumpkin docs: https://pumpkinmc.org/

## Building & Running

```bash
cargo build --release -p pumpkin
cargo run --release -p pumpkin
```

## Contributions

Contributions are welcome! See [CONTRIBUTING.md](CONTRIBUTING.md).

## Upstream Credits

This project is forked from [Pumpkin](https://github.com/Pumpkin-MC/Pumpkin) (MIT License).
Upstream community: [Discord](https://discord.gg/wT8XjrjKkf).
