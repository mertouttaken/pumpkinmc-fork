# TerraformGenerator attribution

Adapted from [TerraformGenerator by Hex27 and contributors](https://github.com/Hex27/TerraformGenerator/tree/f687630a2bba0dde7229aba8c08872e7ad0e80fd), distributed under the [Apache License 2.0](LICENSE). The Rust adaptation in `pumpkin-world/src/generation/implementation/terraform.rs` retains this license. Keep this notice and the license with distributions that include it.

Upstream paths relative to `common/src/main/java/org/terraform/`:

- `coregen/HeightMap.java` — CORE plateau and ATTRITION terms.
- `data/TerraformWorld.java`, `data/MegaChunk.java` — coordinate seeding, Java hash and region padding.
- `structure/small/DesertWellPopulator.java` and `structure/small/camp/AbandonedCampPopulator.java` — placement salts, probabilities, habitat selection and well depth.
- `biome/flat/PlainsHandler.java` and `main/config/TConfig.java` — vegetation probabilities and generation defaults.

Additional Rust adaptations in `pumpkin-world/src/generation/implementation/terraform/` retain the same Apache-2.0 license.

- `coregen/TerraformPopulator.java`, `populators/OrePopulator.java`, `populators/AmethystGeodePopulator.java` and `main/config/TConfig.java` — ore settings, height filters, noisy veins and geode shells. Rust uses bounded candidate replay, separate seeded draws and chunk-contained geodes.
- `biome/flat/TaigaHandler.java`, `SavannaHandler.java`, `CherryGroveHandler.java` and `ForestHandler.java` — biome-specific tree families and vegetation. The procedural canopies and placement checks are original.
- `coregen/HeightMap.java`, `data/TerraformWorld.java`, `biome/beach/SandyBeachHandler.java` and `biome/mountainous/AbstractMountainHandler.java` — river falloff, climate seeds, shore materials and ridge shaping. The Rust pass adapts the existing surface.
- `cave/CheeseCave.java`, `NoiseRavine.java`, `NoiseCaveRegistry.java` and decorators under `biome/cavepopulators/` — noise scales, suppression, barriers and cluster concepts. The Rust pass interpolates density on a coarse grid and keeps the existing aquifers.

Changes for this fork: Rust noise functions, tapered elevation changes on Pumpkin's existing terrain, local footprint checks, chunk-safe placement, and original procedural geometry for wells, tents and trees. No Bukkit, NMS, Java bytecode or schematic files are bundled.

## Structure adaptation

The original Rust region planner adapted the ring counts and radii from `structure/stronghold/StrongholdPopulator.java`, region selection from `data/MegaChunk.java`, and selected seeds and placement rules from the monument, mineshaft, catacombs and ancient city populators and `main/config/TConfig.java` at the revision above. The current planner uses independent per-family spacing and ring placement informed by Java 1.21.4 settings. Duplicate rejection, vertical bands, rotation, procedural rooms, marker storage, loot tables, encounters, biome packets and search are fork-specific implementations. No upstream schematic or loot assets are included.
