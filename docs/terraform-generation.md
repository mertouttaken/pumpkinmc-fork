# Optional Terraform terrain for Java 1.21.4

The default remains Pumpkin's existing Overworld generator. The optional pass runs only on freshly generated chunks after biome sampling, density, aquifers and surface rules. It never visits stored chunks to decorate them.

## Configuration

Use a separate server directory with an empty world for evaluation. Set these top-level keys in `config/configuration.toml` before the first start. Replace existing keys instead of duplicating them.

```toml
default_level_name = "terraform-preview"
terraform_generation = true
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
- Heightmaps include vegetation and structures. The existing protocol uses a single representative biome per vertical section. Generated names are saved in the fork-specific `PumpkinBiomes` NBT field. Explicit admin biome settings take priority. Legacy chunks without the field retain the existing fallback.
- The same seed does not reproduce a Java TerraformGenerator or Mojang world. This port does not include TG's custom biome registry, schematics, large structures, structure loot, archaeology, or structure location commands. It requires no Spigot runtime.

## Owner verification pending

On a disposable world compare positive and negative coordinates, revisit a generated area after a clean restart and compare the same seed with chunks requested in another order. Check well water, camp roofs, tree clearance, weather, spawn choices, F3 biome names and old-world loading. Also check veins across X/Z zero, geode crystals, river banks, cliff crossings, cave pools, and dripstone attachment. No runtime or performance claims are made.

See [upstream revision, license and changes](../THIRD_PARTY/TerraformGenerator/README.md).
