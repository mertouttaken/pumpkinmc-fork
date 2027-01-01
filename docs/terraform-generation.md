# Optional Terraform terrain for Java 1.21.4

The default remains Pumpkin's existing Overworld generator. The optional pass runs only on freshly generated chunks after biome sampling, density, aquifers and surface rules. It never visits stored chunks to decorate them.

## Configuration

Use a separate server directory with an empty world for evaluation. Set these top-level keys in `config/configuration.toml` before the first start. Replace existing keys instead of duplicating them.

```toml
default_level_name = "terraform-preview"
terraform_generation = true
terraform_disabled_features = []
seed = "20270101"
```

Keep the mode and seed stable for that world. Switching modes affects new chunks only and may create visible boundaries. Removing the setting or setting it to false restores the default generator for future chunks. It does not undo terrain saved to disk.

## Current scope

- Grass, sand and red sand at Y 64–99 receive a bounded surface adjustment of −3 to +5 blocks. A second pass shapes additional lowland river channels, adds layered shores, and raises eligible mountain ridges by up to 14 blocks. Temperature and moisture blend two noise scales and select temperate forest variants. Pumpkin still supplies the base biome distribution, oceans and aquifers.
- A 32×32 chunk region has two candidate positions per structure type. Wells roll 30% and camps roll 70% before biome and slope checks. The 7×7 footprint must fit on suitable ground. Wells use a lined shaft with water at the bottom. Camps have a tent, fire ring, workbench and lantern.
- Oak, birch, spruce, cherry and acacia have separate canopy profiles. Ground cover includes flowers, petals, sweet berry bushes, ferns, cacti and sugar cane beside water.
- Fifteen deposit rules cover eight ore types, extra gold in badlands, mountain emeralds and six host-rock or gravel deposits. The generator replays candidate positions from adjacent source chunks to continue veins across borders. It only writes the current chunk. Existing ore blocks are retained. Pumpkin's original large veins remain in place, so ore abundance can differ from upstream.
- Geodes roll a 5% candidate chance before the rock and height checks. Radius-seven geodes stay inside one chunk and have basalt, calcite, amethyst, budding amethyst and oriented clusters. Geometry is adapted and centers are limited to local X/Z 7–8.
- Underground generation uses noise caves, ravines up to 50 blocks deep, protection near bedrock and roofs, mossy pockets, supported water pools and pointed dripstone. Cave and vegetation distribution are unmeasured.
- Changing generation versions can make existing borders visible. Only new chunks get these additions. Follow the [transfer roadmap](terraform-roadmap.md) for remaining work.
- Heightmaps include vegetation and structures. The fork keeps section names in `PumpkinBiomes` for legacy readers. New chunks use `PumpkinGeneration` for a local name palette, 1,536 four-block cells in YZX order and outstanding structure work. The packet writer uses single, indirect or direct palettes per section. Administrator overrides win. Old chunks retain their section or default fallback.
- The same seed will differ from Java TerraformGenerator and Mojang worlds. Layouts, loot, spacing and encounters are local adaptations. No Java schematics, Bukkit runtime, custom biome registration or archaeology tables are bundled.

## Selecting features

Add strings to the top-level list to disable individual passes before generating an area. For example, `terraform_disabled_features = ["outpost", "geodes"]`. Available pass names are `landscape`, `caves`, `minerals`, `geodes`, `woodland`, `well`, `camp`, `structures` and `dense_biomes`. The structures switch controls the following nineteen names, which can also be disabled individually.

| Group | Structure names |
| --- | --- |
| Small sites | `dungeon`, `shipwreck`, `igloo`, `swamp_hut`, `ruined_portal` |
| Additional sites | `mansion`, `jungle_pyramid`, `trail_ruins`, `buried_treasure` |
| Settlement | `village` |
| Larger sites | `mineshaft`, `catacombs`, `pyramid`, `outpost`, `monument`, `ruins`, `ancient_city` |
| Progression | `stronghold`, `trial_chambers` |

Each family uses its own placement rules. Random-spread sites use Java 1.21.4 spacing, separation and salt inputs. Mineshafts roll per chunk and strongholds use 128 candidates across eight rings. Terrain probes, biome selection, overlap checks and procedural layouts are local to this fork. Matching seeds do not guarantee matching Java coordinates. Keep settings fixed across generated borders. Catacombs are a custom extension requiring top-level `terraform_catacombs = true`.

Use `/locate structure village` or `/locate stronghold` at permission level 2. Aliases include `desert_pyramid`, `pillager_outpost` and `ocean_monument`. Bounded searches check nearby planned candidates and may miss distant valid sites. Console searches start at the origin. Old chunks may predate the planned site. One search runs at a time.

## Initial world spawn

Before the first player connects, a world without level metadata searches its starting chunk and eight neighbors for a level 3×3 patch of full, dry blocks with three clear blocks above each one. The entire patch must fit in the landing chunk. On first login that chunk is sent before the teleport. Movement is ignored until teleport confirmation. If necessary it samples eight directions at increasing distances up to 128 chunks. When no candidate is found, only a new world may get a 3×3 stone platform in empty air. The selected anchor is saved through the normal level checkpoint. Existing anchors and operator choices remain unchanged. If a saved landing becomes unsafe, players may temporarily land nearby without moving the compass anchor.

## Gameplay scope

- Village plots are seeded and rotate together. A village has 12–16 lots, a central covered well, a bell and lit paths. Every plan includes a weaponsmith forge, a library, a temple, a pen, a crop field and homes. Other trades vary by seed. The forge includes a grindstone, two furnaces, an anvil and a chest with its own loot pool. A barrel at a fisherman's shop is a job block. Houses use biome-specific beams, walls, doors and roofs for plains, taiga, snowy, savanna and desert styles. The plan is procedural and uses one anchor elevation, so it can cut into slopes. It does not reproduce the Java village template and jigsaw pools.
- Villager, golem, cat and livestock markers use normal mob admission. Workstations are placed within the job search radius of their villager. Clearance, difficulty and entity limits can affect which inhabitants appear.
- New structures use oriented chests with seeded local loot. Previously generated barrels retain their original block type and pending loot. A pending marker is consumed when the inventory initializes. Standard containers and spawners use the server's existing persistence. World ticks process up to eight queued chunk entries at a time.
- Trial rooms activate within 12 blocks of survival or adventure players. Zombies, spiders and skeletons or breezes guard three waves. Living mobs of these kinds within 14 blocks delay progress. Clearing the waves drops a trial key and starts a cooldown of 1,800 queue visits. Each vault stores rewarded player UUIDs. Bad Omen becomes Trial Omen nearby. Ominous waves attempt four spawns per wave and drop an ominous key. The two vault types use separate markers.
- Strongholds include a library, cells, a silverfish spawner and portal frames with individual eye rolls. Inserting an eye checks all twelve frame states and orientations before creating the portal. Mineshafts include chest minecarts and cave spider spawners. Ancient cities use sculk and a reinforced arch.
- Pyramids have a pressure plate above TNT and four buried chests. Igloos can have a basement. Outposts include a cage and tent. Swamp huts use witch and cat markers. Ruined portals vary in damage and size.
- Shipwrecks have section-specific loot. Map chests register a filled chart. A bounded background locate request adds a treasure marker when it finds a suitable beach. Ocean ruins vary by temperature. Monuments have gold, wet sponges and three elder guardian markers. Loot pools are local approximations and omit some item metadata.

## Dimension and structure update

1. Search new terrain for `/locate structure mansion`, `jungle_pyramid`, `buried_treasure` and `trail_ruins`. Manor rooms can contain illagers. Jungle dispensers get arrows and treasure chests include a heart of the sea.
2. Variant searches filter candidates for `shipwreck_beached`, `ocean_ruin_warm`, `ocean_ruin_cold`, `mineshaft_mesa`, village styles and biome-specific ruined portals. Mesa mine supports use dark oak.
3. The mansion and buried ruins share seeded room growth. Rooms attach at cardinal sockets and reserve a grid cell. The child keeps its parent direction so doorways can cross chunk boundaries. Village roads grow toward occupied weighted sockets. Each plot reserves its roof envelope and faces a road. Java template pools and general data pack Jigsaw processors are not implemented.
4. Ignite an empty obsidian frame with flint and steel. Nether travel scales the horizontal coordinates by eight. A player remembers the last counterpart. The return link survives a reconnect. If the search finds no supported landing, a portal can form on a ledge in a verified empty volume. Nether searches include `fortress`, `bastion_remnant`, `nether_fossil` and `ruined_portal_nether`.
5. With `allow_end` enabled, complete a stronghold portal and enter the End on an obsidian platform. The central island has crystal towers and a dragon marker. Dragon death creates an exit, an egg and a gateway pair. Use `/locate structure end_city` in the End. New ships place elytra in a frame. Existing ships retain their previous loot.
6. Test both vault types with separate players and check the cooldown after a restart. The encounter uses a simplified wave controller. Ominous projectiles, full equipment distribution and exact reward probabilities remain open.

The server loads the Nether under `world/DIM-1` and the End under `world/DIM1`, relative to the configured level directory. Back up the entire level together. Each dimension has its own storage, entity, map, device and checkpoint files. Player profiles retain their dimension and last portal. Storage uses 24 sections internally. On the wire, the Overworld uses 24 sections starting at Y=-64 and the Nether and End use the 16 sections starting at Y=0. The terrain functions, portal pairing, End fight, room geometry, loot and spawn rules are approximations. Vanilla seed parity, full tower reconstruction during the four-crystal ritual, a full portal index, jungle lever puzzle and exact Java biome noise remain open. Only the server owner performs in-game verification.

## Owner verification pending

On a disposable world compare positive and negative coordinates, revisit a generated area after a clean restart and compare the same seed with chunks requested in another order. Check well water, camp roofs, tree clearance, weather, spawn choices, F3 biome names and old-world loading. Also check veins across X/Z zero, geode crystals, river banks, cliff crossings, cave pools, and dripstone attachment. No runtime or performance claims are made.

See [upstream revision, license and changes](../THIRD_PARTY/TerraformGenerator/README.md).

Check rotated rooms across chunk boundaries, chest and legacy barrel persistence, village doors and beds, trial progress on reconnect, operator searches and old biome overrides.

## Optional generation settings

In the basic configuration, the following values preserve existing defaults.

```toml
vanilla_terrain_profile = false
generation_packs = []
```

Setting `vanilla_terrain_profile = true` selects the terrain pass with Pumpkin base terrain, skips custom landscape, caves, camp and catacombs, and selects the alternate mineral distribution. Other decoration and structure rules still apply. Existing chunks stay intact. Keep the same settings for the life of a level to avoid seams.

For a local pack named `example`, use `generation_packs = ["example"]`. Supported inputs include these paths relative to the level.

- `datapacks/example/data/minecraft/worldgen/structure_set/villages.json` overrides placement spacing, separation and salt for the local village generator. Only mapped random-spread sets are read. Invalid placement settings discard the placement overrides together.
- `datapacks/example/data/minecraft/loot_table/chests/simple_dungeon.json` is an example of the directory layout. Consult `TABLES` in [structure_loot.rs](../pumpkin/src/world/structure_loot.rs) for accepted paths. Only supported pools, item and empty entries, weights, uniform or constant rolls and simple set-count functions are read. Unsupported tables fall back to local generation.

Pack directories are processed in configuration order. Later overrides take priority. Each subsystem caches its configuration on first use. Restart after edits. This loader does not handle archives, custom namespaces, registry reload or arbitrary pack content. See the [phase notes](vanilla-progress-1.21.4.md).
