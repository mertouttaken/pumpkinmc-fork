# TerraformGenerator attribution

Adapted from [TerraformGenerator by Hex27 and contributors](https://github.com/Hex27/TerraformGenerator/tree/f687630a2bba0dde7229aba8c08872e7ad0e80fd), distributed under the [Apache License 2.0](LICENSE). The Rust adaptation in `pumpkin-world/src/generation/implementation/terraform.rs` retains this license. Keep this notice and the license with distributions that include it.

Upstream paths relative to `common/src/main/java/org/terraform/`:

- `coregen/HeightMap.java` — CORE plateau and ATTRITION terms.
- `data/TerraformWorld.java`, `data/MegaChunk.java` — coordinate seeding, Java hash and region padding.
- `structure/small/DesertWellPopulator.java` and `structure/small/camp/AbandonedCampPopulator.java` — placement salts, probabilities, habitat selection and well depth.
- `biome/flat/PlainsHandler.java` and `main/config/TConfig.java` — vegetation probabilities and generation defaults.

Changes for this fork: Rust noise functions, tapered elevation changes on Pumpkin's existing terrain, local footprint checks, chunk-safe placement, and original procedural geometry for wells, tents and trees. No Bukkit, NMS, Java bytecode or schematic files are bundled.
