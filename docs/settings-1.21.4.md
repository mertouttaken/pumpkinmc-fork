# Pumpkin 1.21.4 Server Settings

Edit the sections from [features-example.toml](features-example.toml) inside the server's `config/features.toml`. Do not add the same table header twice. Settings are read at startup. At 20 TPS, 20 ticks equal one second.

For connection limits, packet budgets and live reload, see [PacketGuard](packetguard.md). These settings use a separate `config/packetguard.toml` file.

## Minecart switches

Each key under `[minecarts]` in `config/features.toml` defaults to `true`. Set an individual value to `false` and restart the server to disable that type. For example, `tnt_minecart = false` leaves ordinary TNT and other carts unchanged.

```toml
[minecarts]
minecart = true
chest_minecart = true
hopper_minecart = true
furnace_minecart = true
tnt_minecart = true
command_block_minecart = true
spawner_minecart = true
```

Disabled types cannot be placed, dispensed or admitted to the world. Existing carts stay in the mob save with their cargo and timers paused. **An armed TNT cart resumes its saved countdown when re-enabled.** Back up `pumpkin-mobs-v1.json` before changing a live world. These switches control entity availability. A spawner cart switch does not add a spawning engine or a new item.

Keep `minecart_improvements` at the root of the file for the experimental movement protocol. The separate `[gameplay]` setting `tnt_block_damage = false` allows TNT blasts to damage entities while preserving blocks.

## Spawners and Mob Limits

`/spawner give Alex zombie 2` gives online player Alex two zombie spawners. Requires OP level 2. Accepts a single player, count `1–2304` and a living mob ID. Mob names are case-insensitive and may include the `minecraft:` prefix. If the inventory has no space, the action is cancelled. The mob type is carried in the 1.21.4 `item_name` component. Placed spawners are persisted in `pumpkin-spawners-v1.json` inside the world folder; include this file in backups.

Defaults verified from the Java 1.21.4 JAR `BaseSpawner` constructor and Mojang mappings:

| `[spawner]` key | Default | Behavior |
| --- | ---: | --- |
| `MinSpawnDelay` | 200 | Minimum delay |
| `MaxSpawnDelay` | 800 | Exclusive upper bound; fixed delay when equal |
| `SpawnCount` | 4 | Attempts per cycle |
| `MaxNearbyEntities` | 6 | Nearby count of the same species |
| `RequiredPlayerRange` | 16 | Distance to a live non-spectator player, in blocks |
| `SpawnRange` | 4 | Horizontal spread, in blocks |

New spawners start with a 20-tick delay. A new delay is rolled on success or when hitting the nearby-entity cap. Failed placements keep the timer at zero. `performance.mob_spawner_tick_rate` defaults to `1` (`0` disables it). Activation requires a living, loaded, non-spectator player. Placement checks the mob body against loaded blocks and nearby living mobs and players. Light and collision checks remain approximate. Supported mob saves retain spawner origin for XP rules. Older records without that field default to natural origin. Trial spawners and external chunk NBT spawner data are not supported.

In `[chunk_mob_limits]`, `ZOMBIE = 100` is evaluated per 16×16 chunk. Removing a mob type removes its limit; `0` blocks new spawns. Natural spawning, spawners, spawn eggs, breeding and `/summon` all share this check. Mobs walking in from another chunk or loaded from disk are not deleted; if a chunk exceeds its cap, new spawns pause until the count drops.

## Settings Applied from Server-Config Review

| Source | Pumpkin Equivalent & Scope |
| --- | --- |
| `bukkit.yml` | `spawn_limits` sets per-world natural spawn caps; `ticks_per` sets ticks between attempts; `chunk_gc.period_in_ticks` schedules save/unload scans for unwatched chunks (`0` disables scans). |
| `spigot.yml` | `performance.mob_spawn_range` in chunks (clamped to simulation distance and 8); `item_despawn_rate` for dropped items; `arrow_despawn_rate` and `trident_despawn_rate` for in-flight timeouts (post-impact grounded arrow simulation is tracked separately); `merge_radius` in blocks for newly dropped items and XP (matching items/components merge up to max stack size). |
| `paper.yml` | `performance.chunk_tasks_per_tick` caps chunk sends per player and chunk-GC work per cycle (does not limit world-gen threads); `entity_tracking_range.player_collisions = false` disables contact pushing among players on the same team (may conflict with team-based plugins). |
| `tuinity.yml` | `max_unacked_chunk_batches` caps in-flight chunk batches before client acknowledgment (client batch rate is also clamped to `1–64`). |
| `purpur.yml` | `piston_push_limit` block count; `breeding_delay_ticks` cooldown after breeding. |
| `server.properties` | `spawn_animals` and `spawn_monsters` toggle natural spawning separately. Network, world and authentication settings are not imported. |

Natural spawning in this build is limited to loaded surfaces for cow, sheep, pig, chicken, zombie, skeleton and creeper, gated on passive light (`>= 9`) and hostile darkness (`block light == 0` and `sky light <= 7`). Full biome distribution and cave spawns are not yet implemented. `allow_end` checks the dimension list; this fork only creates the Overworld.

`entity_tracking_range` limits non-player entity tracking by horizontal block distance and watched chunks. `hysteresis` adds exit margin to reduce boundary flicker. `update_interval_ticks` sets tracker refresh cadence. `entity_activation_range` sets active distance for ground animals and pursuing mobs (`0` keeps them always active). `wake_up_inactive` (`every` / `for`) controls how often and for how many ticks distant mobs wake.

`hopper.items_per_second = 2.5` targets one item every 8 ticks at 20 TPS (input and output tracked separately). `pickup_interval_ticks` controls ground-item scan cadence. `disable_move_event` disables transfer events.

`[auto_piston]` automatically harvests crops growing in front of a piston without redstone. Defaults to `enabled = false` for vanilla parity. `delay_ticks` (default `10`) sets harvest delay, `include_sticky_piston` enables sticky pistons, `disabled_worlds` lists excluded worlds and `crops` lists target block names (`sugar_cane`, `bamboo`, `cactus`, `melon`, `pumpkin`, `kelp`, `kelp_plant`).

`[mob_ai]` tunes advanced mob AI: 3D A* pathfinding (`astar_enabled`, `astar_max_expansions`, `astar_repath_interval_ticks`), flying/aquatic 3D movement (`flying_and_aquatic_ai`), species-specific hostile mechanics (`skeleton_strafing`, `spider_climbing_and_leap`, `enderman_teleport`, `blaze_volley_count`, `boss_and_ghast_griefing`), boss AI (`boss_ai_enabled`, `warden_sonic_boom`) and villager professions/leveled trading (`villager_professions_and_leveling`, `villager_trade_limit`). Village raids are excluded for Skyblock.

Under `[redstone]`, `dispenser_trigger_delay_ticks` defaults to 4 ticks and applies to [dispensers, droppers and crafters](../pumpkin/src/block/blocks/redstone/dispenser.rs). The [comparator](../pumpkin/src/block/blocks/redstone/comparator.rs) has its own `comparator_enabled` switch and a fixed 2-tick delay. Use `dispenser_tnt_and_fluids` for TNT and fluid actions and `slime_honey_pistons` for slime and honey piston mechanics.

`[world_physics]` manages falling blocks (`falling_blocks_enabled`, `anvil_fall_damage`), fluid physics (`fluid_flow_enabled`, `infinite_water_sources`, `lava_water_reactions`), fire spread (`fire_spread_enabled`) and persistent Beacon AoE (`beacon_aoe_enabled`, `beacon_pulse_interval_ticks`).

`[survival]` individually toggles drowning (`drowning_enabled`), fire/lava/campfire/magma hazards (`fire_and_lava_hazards`), powder snow freezing (`powder_snow_freezing`), cactus/sweet berry damage (`cactus_and_berry_damage`), suffocation (`suffocation_damage`), void damage (`void_damage_enabled`), shield blocking (`shield_blocking_enabled`), Totem of Undying (`totem_of_undying_enabled`), the armor/toughness formula for players, naturally equipped mobs and horse body armor (`vanilla_armor_formula`, independent of wolf armor and closed Shulker shells) and Skyblock Breeze Heavy Core drops (`skyblock_heavy_core_breeze_chance`, default `0.075`).

`[gameplay]`, `[blocks]`, `[entities]`, `[combat]` and `[limits]` add Paper/Purpur-style tuning with vanilla defaults: anvil level cap & break chance, Silk Touch spawners & `spawner_break_xp_enabled`, furnace cook/fuel multipliers, global XP multiplier, Mending ratio, Ender Pearl damage, Chorus Fruit radius, lightning fire, villager restock/demand/golem toggles, TNT/Creeper/End Crystal block damage, copper oxidation, frosted ice melting, sponge limits, campfire cook time, beehive occupant cap, TNT fuse, natural mob equipment & Looting cap, Iron Golem poppy toggle, `spawner_ignore_light_level` & `spawner_mob_xp_enabled`, Sniffer/Allay cooldowns, fishing wait range, hurt invulnerability ticks, crit multiplier, shield disable ticks, sweep attack, firework damage, explosion knockback, per-chunk entity/item caps, max explosion power and `chunk_packet_cache_max_entries`.

`messages` configures text for commands, whitelist checks, bans, IP bans, version mismatches, capacity, shutdown and restarts. Placeholders such as `{command}`, `{version}`, `{reason}` and `{player}` depend on the message.

The whitelist is disabled by default. When `[whitelist].enabled` is true, [login](../pumpkin/src/net/mod.rs) checks `players` for a case-insensitive player name or matching UUID. The level 3 `/whitelist` command manages the live list and reloads `[whitelist]` from `config/features.toml` ([vanilla Phase 7](missing-vanilla-1.21.4.md)).

The [default command registry](../pumpkin/src/command/commands/mod.rs) assigns `/timings` and `/fill` to OP level 2 and `/stop` to OP level 4. It has no `/restart` command. In the [shutdown path](../pumpkin/src/lib.rs), `performance.save_on_restart` controls bulk player saves only when the restart flag is set. Ordinary shutdown still attempts to save all players.

## Protocol and Plugin Coverage

Reviewed against the [Spigot API GitHub repository](https://github.com/SpigotMC/Spigot-API), the [1.21.4 source snapshot](https://hub.spigotmc.org/nexus/content/repositories/snapshots/org/spigotmc/spigot-api/1.21.4-R0.1-SNAPSHOT/) and the [Purpur 1.21.4 source tree](https://github.com/PurpurMC/Purpur/tree/51aafbc731b33dfebc4b6180970570cfbbd14d3c). Spigot `1.21.4-R0.1-20250325.160956-56` contained 281 `*Event.java` files (including superclasses) and Purpur contained 19 direct event classes.

[Gameplay events](../pumpkin/src/plugin/api/events/gameplay.rs) hook into interaction, inventory, movement, command, plugin-channel, vehicle, TNT and spawner paths. [Network events](../pumpkin/src/plugin/api/events/network.rs) expose incoming and outgoing Play packets to Rust plugins. Java plugins do not run natively. In online mode, signed chat and signed command arguments are verified using Mojang `playerCertificateKeys` and RSA-SHA256; unverified or offline chat is sent as `disguised_chat`. See [protocol-1.21.4.md](protocol-1.21.4.md) for the full 234-entry packet audit.

Villager stock is shared between viewers. Turning off `mob_ai.villager_professions_and_leveling` uses separate saved stock for the fixed farmer offers. Turning off `gameplay.villager_demand_pricing` removes the demand surcharge while keeping personal cure and trading discounts. Turning off `gameplay.villager_restock_enabled` also pauses trading score decay. See [Phase 14.8](missing-vanilla-1.21.4.md#phase-148--villager-trading-and-personal-discounts) for the pricing rules.

3D A* pathfinding, flying/aquatic 3D movement, boss AI and villager professions are configured under `[mob_ai]` above. Phases 1–5 and 7–14 (including Guardian/Elder Guardian, End Crystal, Allay, Sniffer, Piglin bartering, Charged Creeper heads, Skyblock engine polish and Phase 14 stabilization) are tracked in [missing-vanilla-1.21.4.md](missing-vanilla-1.21.4.md).

## Out of Scope (Intentionally Excluded)

- **Advancements** (full vanilla advancement catalog), **Phase 6 Trial Chambers**, **Village Raids / Raid Omen** and **Phantom mobs / insomnia spawning** are out of scope for this fork.
- **Nether & End dimensions / portals** and **world & structure generation** are out of scope.
- The [vanilla backlog](missing-vanilla-1.21.4.md) excludes `/execute`, `/clone`, `/data`, `/locate`, `/restart`, `/pumpkin`, `/transfer`, `/me`, `/msg`, `/worldborder`, `/item`, `/loot`, `/recipe`, `/spreadplayers`, `/tag`, `/trigger`, `/attribute`, `/ride`, `/tick` and `/random`.