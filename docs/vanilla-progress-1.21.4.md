# Java 1.21.4 compatibility work through V40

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

## V01–V20 changes and outstanding work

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

## V21–V40 changes and outstanding work

These entries describe a partial implementation. All phase gates still require the comparisons in the [plan](vanilla-parity-1.21.4.md). The additional scenarios in the [ledger](vanilla-evidence-1.21.4.csv) have no gameplay results yet.

| Phase | Changes | Open work |
| --- | --- | --- |
| V21 | Effect flags survive movement updates and are sent to late viewers | Per-species metadata, passenger and removal ordering, tracker churn |
| V22 | Spawner counts use intersecting live entity bounds. Spawn checks use dimension limits. Added patrol, trader, Warden and insomnia scheduling | Natural pack distribution, local caps, special spawn timing and reinforcements |
| V23 | New target acquisition accounts for sneaking and invisibility with armor. Retaliation and Warden detection take separate paths | Individual senses, memory, navigation and species exceptions |
| V24 | Three or four villagers need a visible threat for a golem attempt. Calm clusters require five. [Raid snapshots](raid-advancements-1.21.4.md) retain wave state, member identities and kill credit across saves | Sleep history, per-villager eligibility, cooldowns, POI lifecycle, trades and raids |
| V25 | Relative movement uses quantized endpoints. Oversized deltas use position sync | Vehicle, elytra, swimming, collision and correction traces |
| V26 | Invisibility and glowing flags track effect changes and expiration separately from fire and posture | Full effect stacking, combat sequences, exhaustion and damage attribution |
| V27 | Pearl owner death and decorated pot hits consult game rules. Frame and vehicle drops respect entity drops | Impact ordering, disconnected owners, all components and deferred use actions |
| V28 | Successful recipe batches and normal craft outputs contribute to statistics | Recipe book, all special outputs, menu rollback and every enchantment provider |
| V29 | Fill and setblock use dimension bounds, state comparisons and neighbor notifications. Destroy permits normal drops | Full property syntax, support and shape coverage, multi-block and block entity replacements |
| V30 | Hopper item pickup now triggers comparator updates after releasing menu locks | All container types, lock contention, cart interactions and save/reload |
| V31 | Comparators read oriented normal and glow frames through support blocks and refresh on rotation or removal | Analog edge cases, scheduled tick ordering, pistons, observers and quasi-connectivity |
| V32 | Snow accumulation samples watched cold columns with light and layer checks. Water and lava conversion use game rules | Altitude and regional temperature, ice formation, support exceptions, fire and vine spread |
| V33 | Client settings use checked view distance conversion. Login uses current debug, recipe and respawn preferences | Pack negotiation, reconnect, transfer and authentication comparisons |
| V34 | Position synchronization fallback and packet source index | Validate fields, legal states, ordering and side effects for every packet |
| V35 | Existing player appearance and handedness are sent to joining viewers. Debug state updates across dimensions | Team visibility, signed chat, filtering, scoreboard and TAB behavior |
| V36 | Console edits, edit volume checks, restricted command blocks and bounded chains | Execute chains, result storage, selectors, macros, scheduling and permission checks |
| V37 | [Local Java advancement catalog](raid-advancements-1.21.4.md), criterion groups, recipe unlocks, XP and item counters | Other interaction paths, triggers, criteria, rewards, maps, books and history |
| V38 | One typed declaration covers all 52 catalog rule names and defaults plus the existing pvp extension. Dimensions share the Overworld rules | Compare rule behavior, startup and operator controls |
| V39 | Comparison scenarios include shared inventory recovery and the 22 game rule follow-ups | Run on separate fresh and imported copies with owner approval. Preserve original saves |
| V40 | Report reconciles catalog rows, scenario IDs, evidence state, source revision and release hash | Independent review, reproducibility, verified gameplay evidence and resolution of every discrepancy |

### Operator notes

- The Overworld rule file is authoritative on startup. After saving, dimension rule files can reflect those shared values. Back up earlier per-dimension overrides before running this revision.
- The [22-rule follow-up](game-rules-1.21.4.md) covers the previously unreferenced settings. All 52 catalog names and defaults match. The static report lists candidate source locations per rule. Only the comparison scenarios can establish observable behavior, and those remain open.

### Release review

From the source root, regenerate the inventory above and supply a binary built from the intended revision. Keep the report outside the Git checkout.

```powershell
python tools/parity_report.py --inventory ../build/parity-1.21.4.csv --binary target/release/pumpkin.exe --jar "$env:APPDATA\.minecraft\versions\1.21.4\1.21.4.jar" > ../build/coverage-1.21.4.json
```

Use repeated `--evidence <file.csv>` arguments for external observations. Copy the relevant ledger rows into a file outside the checkout and add a `release_sha256` column containing the binary hash from the report. Keep the same scenario, catalog, reference and phase. Each open, unobserved summary case accepts one external result. Inventory cases use the generated IDs and the same evidence schema. Duplicate results and unknown IDs are rejected. Changing the release hash or revision makes prior approvals stale. Only a clean matching revision with the required owner fields can retain an accepted state. The script cannot authenticate an observation or prove that the provided binary came from that checkout.

The packet index lists source candidates for the 234 entries in the fork catalog. A candidate can be a direct packet ID, a constructor, an alias or a helper call. Confirm the call path manually. The scanner cannot verify semantics, compile-time paths, registry order or wire formats. No case receives a pass from a static scan.

## Review order

1. Verify dimension transfers and shutdown/reopen on a disposable copy before relying on persistence changes. Compare client light, biome and height data with the same world positions.
2. Compare newly generated chunks using fixed seeds, including negative coordinates. Record the first mismatch in placement, terrain, piece selection or population. Existing chunks keep their previous layout.
3. Interrupt portal, dragon, trial and loot interactions at each saved transition. Check reconnect and repeat activation for duplicate rewards or lost state.
4. Recheck affected earlier cases whenever generation, packs or protocols change. See [generation settings](terraform-generation.md#optional-generation-settings).
