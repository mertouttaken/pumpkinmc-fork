# Java 1.21.4 compatibility work through V20

Protocol 769, data version 4189. All acceptance gates remain open. Use the [scope](vanilla-parity-1.21.4.md) and [evidence ledger](vanilla-evidence-1.21.4.csv) for sign-off. The rows below describe source changes and the next unresolved checks. Keep independent gameplay evidence on the revision that produced it.

## Reproduce the catalog

Run from the source root with Python 3.10+ and an existing output directory. Use a fresh output name to preserve any annotated cases.

```powershell
python tools/parity_inventory.py --out ../build/parity-1.21.4.csv
```

The optional `--jar` argument selects an authorized local archive. The default is the installed Windows client archive. This snapshot used SHA-256 `c17c450c6e72cc51297daa57ce38f800aa01cf022b743daa21a0512d326d894e`. It provides a data reference only. Dedicated server behavior still requires a separate comparison.

The [summary](vanilla-catalog-1.21.4.csv) counts 38,041 rows across base, optional and local resources. The 114,123 generated case rows are drafts. Each has a stable identifier and proposed initial conditions. Fill in dimension, actual inputs, observations, tolerances and evidence before review. Refine default coordinates and players for each case. Keep annotated evidence separate from generated files.

- Parsed content matches for 1,370 recipes, 60 noise definitions, seven noise settings and 1,015 block loot tables. An additional 60 local block bindings share a matching table under another key. Recipe matching preserves multiplicity.
- 546 tag member lists match after expansion. Sixteen base tag definitions and three wolf variants lack entries in the compared local catalogs. Separate code paths may still supply behavior.
- All 65 local biome payloads match a subset of the corresponding definitions. Generation and spawning need independent coverage.
- Unmapped means the tool lacks a direct comparison. Unverified identifiers come from fork data alone. Neither status establishes a behavior gap or a pass.

## Changes and outstanding work

| Phase | Implemented in this pass | Still required for acceptance |
| --- | --- | --- |
| V01 | Version checks, resource inventory, local IDs and owner assignment | Reconcile server IDs, properties, commands, packet states and save schemas |
| V02 | Positive, boundary and negative case drafts | Capture reproducible reference outputs and permitted variation per case |
| V03 | Opt-in terrain profile preserves existing operator settings | Reconcile all effective gameplay, extension and performance defaults after restart |
| V04 | Tick query, rate, freeze, unfreeze, step and sprint controls | Player ticking while frozen, scheduling order, border and catch-up comparisons |
| V05 | Dimension-specific wire sections, light masks, biomes, heightmaps, sea levels and bounds | Compare transfer and first-join packets at both height limits and verify lighting |
| V06 | Recompute saved heightmaps and guard marker identity | Round-trip entities, POI, pending ticks, items and Java world imports |
| V07 | Cache invalidation across adjacent chunks and stale packet protection | Ticket lifetimes, unload ordering, light propagation and cross-dimension writes |
| V08 | Ordered directory overrides for selected placement and loot data | Registry lifecycle, functions, tags, feature flags, reload rollback and sync |
| V09 | Seeded treasure chance and triangular city placement | Sample density, climate and random streams across coordinate boundaries |
| V10 | Optional core terrain without custom landscape and cave passes | Surface rules, aquifers, carving, blending and seams |
| V11 | Alternate ore bands, attempts and exposure handling | Vein geometry, decoration ordering, vegetation, geodes and remaining features |
| V12 | Seeded Nether biome cells and outer End biome selection | Compare complete columns, island shapes, climate transitions and world presets |
| V13 | Treasure offset, spread settings, bastion and fossil biome restrictions | Match starts, bounds, tags, locate and saved references for every set |
| V14 | Named connectors, weighted choices, collision and depth limits in local layouts | General pool loading, projection, joints, fallback and processor ordering |
| V15 | Abandoned village generation, inhabitants and building details | Compare every Overworld layout, interior, trap, path and population variant |
| V16 | New End ships have two chests and a framed elytra | Verify orientations, support, fortress and bastion variants, city graphs and loot |
| V17 | Collapse invalid portal interiors on frame changes | POI lookup, border clamping, entity travel, passenger handling and cooldown |
| V18 | Saved four-crystal ritual, interruption handling and first-egg guard | Full fight phases, tower rebuilding, gateway order, XP and resume comparisons |
| V19 | Participant scaling, mid-round ominous conversion and participant rewards | All trial configurations, cooldowns, vaults, archaeology and reconnect cases |
| V20 | Seeded local rolls and bounded weighted container table overrides | Resolve remaining 222 unmapped base tables, nested calls, contexts, components, random sequences and deferred opening |

## Review order

1. Verify dimension transfers and shutdown/reopen on a disposable copy before relying on persistence changes. Compare client light, biome and height data with the same world positions.
2. Compare newly generated chunks using fixed seeds, including negative coordinates. Record the first mismatch in placement, terrain, piece selection or population. Existing chunks keep their previous layout.
3. Interrupt portal, dragon, trial and loot interactions at each saved transition. Check reconnect and repeat activation for duplicate rewards or lost state.
4. Recheck affected earlier cases whenever generation, packs or protocols change. See [generation settings](terraform-generation.md#optional-generation-settings).
