<div align="center">

# Pumpkin (mert.out fork)

[CI](https://github.com/mertouttaken/pumpkinmc-fork/actions/workflows/rust.yml/badge.svg) [License: MIT](https://claude.ai/chat/LICENSE) [Minecraft](https://img.shields.io/badge/Minecraft_Java-1.21.4-blue) [Protocol](https://img.shields.io/badge/protocol-769-blue) [Rust](https://img.shields.io/badge/Rust-edition_2024-orange)

</div>

This repository is a **fork of [Pumpkin](https://github.com/Pumpkin-MC/Pumpkin) maintained by mert.out**, a Minecraft Java server written entirely in Rust. The target version is pinned to **Minecraft Java Edition 1.21.4 (protocol 769)**. The fork extends protocol coverage, gameplay mechanics, persistence and administration commands.

> [!IMPORTANT] The project is under active development and does not claim full vanilla parity. Most features are verified at the source and build level. Most in-game testing has not been done yet (see [Verification status](https://claude.ai/chat/27bcf3d2-e23d-3aa9-a981-07a5cb5cb376#verification-status)).

## Table of contents

- [What this fork changes](https://claude.ai/chat/27bcf3d2-e23d-3aa9-a981-07a5cb5cb376#what-this-fork-changes)
- [Features](https://claude.ai/chat/27bcf3d2-e23d-3aa9-a981-07a5cb5cb376#features)
- [Known limitations](https://claude.ai/chat/27bcf3d2-e23d-3aa9-a981-07a5cb5cb376#known-limitations)
- [Building and running](https://claude.ai/chat/27bcf3d2-e23d-3aa9-a981-07a5cb5cb376#building-and-running)
- [Configuration](https://claude.ai/chat/27bcf3d2-e23d-3aa9-a981-07a5cb5cb376#configuration)
- [World folder and backups](https://claude.ai/chat/27bcf3d2-e23d-3aa9-a981-07a5cb5cb376#world-folder-and-backups)
- [Commands](https://claude.ai/chat/27bcf3d2-e23d-3aa9-a981-07a5cb5cb376#commands)
- [Plugins](https://claude.ai/chat/27bcf3d2-e23d-3aa9-a981-07a5cb5cb376#plugins)
- [Project structure](https://claude.ai/chat/27bcf3d2-e23d-3aa9-a981-07a5cb5cb376#project-structure)
- [Documentation](https://claude.ai/chat/27bcf3d2-e23d-3aa9-a981-07a5cb5cb376#documentation)
- [Verification status](https://claude.ai/chat/27bcf3d2-e23d-3aa9-a981-07a5cb5cb376#verification-status)
- [Contributing, license and credits](https://claude.ai/chat/27bcf3d2-e23d-3aa9-a981-07a5cb5cb376#contributing-license-and-credits)

## What this fork changes

- **Protocol 769 audit:** All 234 packet entries in `assets/packets.json` (78 serverbound, 156 clientbound) have a receive or send path. All seven phases are implemented. Details: [docs/protocol-1.21.4.md](https://claude.ai/chat/docs/protocol-1.21.4.md). "Wired" does not mean every field and game rule is fully verified.
- **Fixed tick scheduling:** Late wakeups do not accumulate. After a long stall the schedule resets so the server does not run a burst of catch-up ticks. The Turkish `/tps` command reports completed ticks per time window.
- **Persistence:** JSON sidecar files in the world folder store chests, furnaces, signs, maps, spawners, mobs, scoreboard, bossbars, gamerules and admin blocks.
- **Gameplay mechanics:** Water and lava flow, falling blocks, inventory and XP drops on death, a zombie movement solver, knockback, spawners, enchanting, brewing, containers and more.
- **Plugin event system:** Packet receive/send, block, player, world, server and gameplay events run by priority.
- **Turkish documentation and messages:** The server settings guide and default player-facing messages are in Turkish.

## Features

This list is based on code review. A checked item does not mean exact vanilla behavior.

**Networking and server**

- [x] `configuration.toml` and `features.toml` configuration
- [x] Server status/ping, favicon and MOTD
- [x] Encryption and packet compression
- [x] Mojang online-mode authentication and offline mode
- [x] Query and RCON
- [x] BungeeCord and Velocity proxy support
- [x] LAN broadcast
- [x] Resource packs, server links and cookies
- [x] Player chat session keys and signed chat verification
- [x] Whitelist, bans, IP bans and OP levels

**World**

- [x] Vanilla noise-router Overworld generation (biomes, aquifers, surface rules)
- [x] Anvil and Linear region formats for chunk saving
- [x] Real `Single`/`Indirect`/`Direct` block-state palettes
- [x] Sky and block light propagation
- [x] World border (including transitions, saved to `level.dat`)
- [x] Time, weather, gamerules and difficulty (difficulty saved to `level.dat`)
- [x] Scoreboard, teams, tab list and bossbars (including custom bossbars)
- [x] Explosions and TNT
- [x] Water and lava flow, infinite water sources, cobblestone/obsidian reactions
- [x] Falling blocks (sand, gravel, concrete powder, anvils, etc.)
- [x] Bubble columns (soul sand)
- [x] Redstone: wire, repeater, button, lever, observer, pressure plate, lamp, piston

**Player and inventory**

- [x] Movement, combat, hunger, experience, death and respawn
- [x] Inventories and menus: chest, double chest, shulker box, furnace, workstations
- [x] Enchanting table, brewing, smithing, cartography, bundles
- [x] Recipe book, statistics and advancement data (stored in player NBT)
- [x] Fishing, arrows, tridents, firework rockets

**Entities**

- [x] Item drops, experience orbs, TNT, falling blocks, projectiles
- [x] Status effects and potions
- [x] Riding and vehicles, boats, horses
- [x] Animals, armor stands, shulkers
- [x] Melee goal and gravity-aware movement for the zombie family (zombie, husk, zombie villager, drowned)
- [x] Baseline mob drops and XP
- [x] Natural spawning: cow, sheep, pig, chicken, zombie, skeleton, creeper

**Server systems**

- [x] 40+ commands (see [Commands](https://claude.ai/chat/27bcf3d2-e23d-3aa9-a981-07a5cb5cb376#commands))
- [x] Spawner block and `/spawner give`
- [x] Hopper transfers
- [x] Native (Rust) plugin API

## Known limitations

- **Single world:** Only the Overworld is created. Nether and End dimension types exist in the registry but are not generated as separate worlds. The `allow_end` setting only controls the dimension list.
- **Mob AI:** There is no full pathfinding, boss behavior, villagers or complete per-species goal rules. Flying and aquatic mobs need separate movement work.
- **Natural spawning** is limited to the seven species above and to loaded surfaces. Full biome distribution, block light and cave attempts are missing.
- **Furnaces:** The three slots are saved on shutdown. Smelting progress and crash recovery are not implemented.
- **Maps** sample loaded chunks with approximate colors.
- **Java plugins (Bukkit/Spigot/Paper) do not run.** Plugins are native libraries written in Rust.
- Light propagation across chunk borders is out of scope. Beacons, automated processing, advanced piston behavior and full loot conditions are incomplete. Trial spawners are not supported.
- Entity saving covers only supported animals, stands and vehicles.

See [docs/packet-phases.md](https://claude.ai/chat/docs/packet-phases.md) and [docs/settings-1.21.4.md](https://claude.ai/chat/docs/settings-1.21.4.md) for the detailed and current limits.

## Building and running

**Requirements:** Rust (stable channel, see `rust-toolchain.toml`), at least Rust 1.85. The project uses Rust edition 2024.

```bash
git clone https://github.com/mertouttaken/pumpkinmc-fork.git
cd pumpkinmc-fork
cargo build --release
./target/release/pumpkin
```

By default the server listens on `0.0.0.0:25565`. On first run a `config/` folder with default configuration files is created in the working directory. Type `stop` in the console to shut down. Sidecar files are saved on shutdown.

### Docker

```bash
docker compose up --build
```

`docker-compose.yml` exposes port 25565 and mounts `./data` as `/pumpkin`. Configuration, world and plugins live in that folder. The image is built on Alpine 3.21. An `egg-pumpkin.json` for Pterodactyl is included, but its default install script clones the **original Snowiiii/Pumpkin** repository. To use this fork, set the `GIT_URL` variable in the panel to this repository's address.

## Configuration

Settings are read from the `config/` folder in the working directory at startup. Missing files are created with defaults. If parsing fails, delete the file and restart the server.

|File|Contents|
|---|---|
|`config/configuration.toml`|Address, seed, max players, view/simulation distance, difficulty, hardcore, online mode, encryption, MOTD, TPS, game mode, favicon, level name|
|`config/features.toml`|Spawner, mob limits, performance, entity tracking, hoppers, messages, whitelist, chunks, networking (Query/RCON/proxy/compression/LAN), commands, PVP, resource pack, server links, player data|

Main defaults: port `25565`, view distance `10`, simulation distance `10`, `online_mode = true`, TPS `20`, default game mode Survival, level name `world`. Example `features.toml` sections are in [docs/features-example.toml](https://claude.ai/chat/docs/features-example.toml). Every key is explained in [docs/settings-1.21.4.md](https://claude.ai/chat/docs/settings-1.21.4.md) (in Turkish).

## World folder and backups

The following sidecar files are written to the world folder. **Include them in backups.**

|File|Scope|
|---|---|
|`pumpkin-signs.json`|Sign text|
|`pumpkin-furnaces-v1.json`|Furnace and smoker slots, chest and hopper storage|
|`pumpkin-mobs-v1.json`|Supported animals, armor stands and vehicles|
|`pumpkin-maps-v1.json`|Map data|
|`pumpkin-spawners-v1.json`|Spawner blocks|
|`pumpkin-scoreboard-v1.json`|Scoreboard, objectives and teams|
|`pumpkin-bossbars-v1.json`|Custom bossbars|
|`pumpkin-gamerules-v1.json`|Gamerule values|
|`pumpkin-admin-v1.json`|Admin blocks and biomes|

The world border and difficulty are saved to `level.dat`. Unreadable region data is left on disk and not deleted.

## Commands

Registered commands: `ban`, `banip`, `banlist`, `bossbar`, `clear`, `damage`, `defaultgamemode`, `deop`, `difficulty`, `effect`, `experience`, `fill`, `gamemode`, `gamerule`, `give`, `help`, `kick`, `kill`, `list`, `me`, `msg`, `op`, `pardon`, `pardonip`, `particle`, `playsound`, `plugin`, `plugins`, `pumpkin`, `say`, `scoreboard`, `seed`, `setblock`, `spawner`, `stop`, `stopsound`, `summon`, `team`, `teleport`, `time`, `title`, `tps`, `transfer`, `weather`, `worldborder`.

## Plugins

Plugins are **native dynamic libraries** placed in the `./plugins` folder (loaded with `libloading`). Each library must export a `plugin` entry function and a `METADATA` symbol. Event handlers run from `Lowest` to `Highest` priority, and cancellable events can be cancelled. Event groups: block (break, burn, place, can-build), player (chat, command, move, teleport, world change), world (chunk load/save/send), server (command, broadcast), gameplay events, and raw `PacketReceiveEvent` / `PacketSendEvent` in the Play stage. Use `/plugins` to list loaded plugins.

## Project structure

The workspace consists of one main binary and ten supporting libraries (about 91,000 lines of Rust).

|Crate|Responsibility|
|---|---|
|`pumpkin`|Server binary: networking, players, entities, blocks, commands, plugin system, world logic|
|`pumpkin-world`|Chunk formats, world generation, noise router, lighting, `level.dat`|
|`pumpkin-protocol`|Packet definitions, encoding and decoding, compression and encryption|
|`pumpkin-data`|Generated block, item, entity, sound and packet data (`assets/`)|
|`pumpkin-registry`|Synced registries, recipes and loot|
|`pumpkin-inventory`|Container and inventory logic|
|`pumpkin-nbt`|NBT reading/writing and serde support|
|`pumpkin-config`|TOML configuration models|
|`pumpkin-util`|Math, random generators, text components, permissions|
|`pumpkin-macros`, `pumpkin-api-macros`|Derive and plugin API macros|

In the code-graph analysis (8,124 nodes, 20,562 edges) the architecture centers on `Server`, `World`, `Player`, `BlockPos`, `CommandSender` and `VarInt`. `Server` holds all worlds, registries, the command dispatcher and plugins. `World` drives the tick, chunk and player flow.

## Documentation

|File|Contents|
|---|---|
|[docs/settings-1.21.4.md](https://claude.ai/chat/docs/settings-1.21.4.md)|Runtime settings and Spigot/Paper/Purpur equivalents (Turkish)|
|[docs/protocol-1.21.4.md](https://claude.ai/chat/docs/protocol-1.21.4.md)|234-entry packet audit (Turkish)|
|[docs/packet-phases.md](https://claude.ai/chat/docs/packet-phases.md)|Seven-phase implementation plan and phase limits (Turkish)|
|[docs/features-example.toml](https://claude.ai/chat/docs/features-example.toml)|Example `features.toml`|
|[memory.md](https://claude.ai/chat/memory.md)|Development workflow and change notes|
|[CONTRIBUTING.md](https://claude.ai/chat/CONTRIBUTING.md), [SECURITY.md](https://claude.ai/chat/SECURITY.md)|Contribution and security reporting|

## Verification status

- CI (`rust.yml`) runs a format check (`cargo fmt --check`), `clippy` and `cargo test`. Debug and release builds run on Linux, Windows and macOS with `RUSTFLAGS="-Dwarnings"`.
- Phase work is verified by compilation, formatting and source review.
- **The maintainer runs in-game and connection tests personally.** A feature being present in code does not mean exact vanilla parity. Approximate values (lighting, bone meal, map colors, the walking-speed model) are noted in the docs.

## Contributing, license and credits

- Contribution guidelines: [CONTRIBUTING.md](https://claude.ai/chat/CONTRIBUTING.md). Commit subjects and descriptions are written in English.
- License: [MIT](https://claude.ai/chat/LICENSE). Copyright © 2025 Aleksander Medvedev.
- This project is a fork of [Pumpkin-MC/Pumpkin](https://github.com/Pumpkin-MC/Pumpkin). The original project and its documentation are at [pumpkinmc.org](https://pumpkinmc.org/). The community [Discord server](https://discord.gg/wT8XjrjKkf) and the sponsorship page ([Snowiiii](https://github.com/sponsors/Snowiiii)) belong to the original author.
- Fork maintained by [mertouttaken](https://github.com/mertouttaken).