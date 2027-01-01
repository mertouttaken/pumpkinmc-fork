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

- Grass, sand and red sand at Y 64–99 receive a bounded surface adjustment of −3 to +5 blocks. Rivers, oceans, cave carving and the underlying biome distribution stay under Pumpkin's control.
- A 32×32 chunk region has two candidate positions per structure type. Wells roll 30% and camps roll 70% before biome and slope checks. The 7×7 footprint must fit on suitable ground. Wells use a lined shaft with water at the bottom. Camps have a tent, fire ring, workbench and lantern.
- Local oak canopies, grass, flowers, cacti and dead bushes use a separate repeatable random stream. Features never write into adjacent chunks.
- Heightmaps include vegetation and structures. The existing protocol uses a single representative biome per vertical section. Generated names are saved in the fork-specific `PumpkinBiomes` NBT field. Explicit admin biome settings take priority. Legacy chunks without the field retain the existing fallback.
- The same seed does not reproduce a Java TerraformGenerator or Mojang world. This port does not include TG's custom biome registry, schematics, large structures, structure loot, archaeology, or structure location commands. It requires no Spigot runtime.

## Owner verification pending

On a disposable world compare positive and negative coordinates, revisit a generated area after a clean restart and compare the same seed with chunks requested in another order. Check well water, camp roofs, tree clearance, weather, spawn choices, F3 biome names and old-world loading. No runtime or performance claims are made.

See [upstream revision, license and changes](../THIRD_PARTY/TerraformGenerator/README.md).
