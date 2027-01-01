# TerraformGenerator port roadmap

Reference [Hex27/TerraformGenerator at f687630a](https://github.com/Hex27/TerraformGenerator/tree/f687630a2bba0dde7229aba8c08872e7ad0e80fd/common/src/main/java/org/terraform). This tracks Rust adaptations separately from Vanilla parity and performance work. Each phase has a limited scope. Source completion never implies visual validation.

| Phase | Rust scope | Java reference | Status |
| --- | --- | --- | --- |
| 1 | Optional Overworld pass, relief, basic vegetation, wells, camps, section biomes | HeightMap, MegaChunk, DesertWellPopulator, AbandonedCampPopulator | Source complete in 63feb04c8 |
| 2 | Ore veins, host rock variants, mineral deposits and regional ore rules | TerraformPopulator, OrePopulator, TConfig | Source complete, owner checks pending |
| 3 | Amethyst geodes with layered crust, cavities and attached crystals | AmethystGeodePopulator | Source complete, owner checks pending |
| 4 | Birch, spruce, cherry and acacia woodland, forest floor and biome-specific ground cover | biome/flat, tree | Source complete, owner checks pending |
| 5 | Biome selection, smooth borders, river valleys, shores, mountains and climate | BiomeBank, BiomeSection, HeightMap, biome/river and beach | Source complete, owner checks pending |
| 6 | Cave networks, lush and dripstone decoration, underground water and ravines | cave, biome/cavepopulators, structure/caves | Source complete, owner checks pending |
| 7 | Cross-chunk structure planning, rotations, terrain checks, block entities and seeded loot | schematic, structure/room, TerraLootTable | Implemented in Rust, owner checks pending |
| 8 | Dungeons, shipwrecks, igloos, huts, ruined portals and other small features | structure/small | Implemented in Rust, owner checks pending |
| 9 | Village roads, houses, workstation placement and inhabitants | structure/village, villagehouse | Implemented in Rust, owner checks pending |
| 10 | Mineshafts, catacombs, pyramids, outposts, ocean monuments, ruins and ancient cities | structure/* | Implemented in Rust, owner checks pending |
| 11 | Strongholds, trial chambers and other features requiring gameplay support | structure/stronghold, trialchamber | Portal rooms, three-wave trials, cooldowns and keyed vaults implemented. End travel and basic ominous trials added in the [dimension update](terraform-generation.md#dimension-and-structure-update) |
| 12 | Per-feature config, locate integration, dense biome palettes and compatibility review | command, main/config, implementation/v1_21_R3 | Implemented in Rust, owner checks pending |

## Compatibility handoff

Phases 7–12 use procedural layouts and the fork's existing block, inventory and entity systems. The bounded region planner is shared by generation and locate. See [scope and limits](terraform-generation.md) before testing a world. The source review covers negative coordinate division, clipping, registry lookup, old chunk defaults and administrator overrides. Gameplay, reload and visual checks are pending. Exact seed parity, custom biome registration and the full Java structure catalogue are outside this adaptation.

## Constraints for every phase

Keep the generator opt-in. Do not edit stored chunks or obtain neighbor locks from generation. Derive stable streams from the world seed and coordinates. Preserve all preexisting structures, fluid boundaries, world height limits and the default generator. Update attribution when adapting more upstream files. Keep large structures disabled until a deterministic layout can be applied independently to each intersecting chunk. Keep storage and plugin changes separate from generation.

Only use source inspection, formatting and compilation unless the owner authorizes runtime checks. Owner checks on a disposable world should cover negative coordinates, different chunk request orders, save/reload, biome boundaries and absence of changes in previously saved chunks. See [configuration and current scope](terraform-generation.md).
