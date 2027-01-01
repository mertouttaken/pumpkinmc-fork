# Java 1.21.4 dedicated server — 100% compatibility plan

Target protocol 769 · branch `master` · source review baseline `69ef478cb`

See [V01–V20 implementation and pending comparisons](vanilla-progress-1.21.4.md). This is a roadmap. No phase has passed its acceptance gate yet. Existing implementations are candidates for reuse. Preserve working code and record the first observed difference before replacing it.

## Definition of done

The target covers all observable, supported Java 1.21.4 dedicated-server behavior with an unmodified client, including world data, configuration, commands, network behavior, multiplayer and persistence. Client rendering, mod APIs and binary identity are outside this server target. Compare standard defaults first, then supported non-default settings and bundled optional features. Keep fork extensions available separately. A setting that changes observable results must be identified in the compatibility profile. Keep security protections enabled and disclose any deliberate behavioral differences.

Use the reference release and locally available, authorized inputs. Implement behavior independently. Keep third-party assets, recordings, reference binaries, credentials and private player data out of Git. If required reference material is unavailable, mark the affected cases blocked.

**100% means all cases in a published, versioned scope passed on the named revision.** Finite checks cannot prove identical behavior for every possible state. Report the denominator, exclusions, remaining risks and build with any result. A known in-scope difference blocks the 100% label.

### Counting rules

- Keep two ledgers. Inventory coverage counts mapped reference entries by family. Behavioral conformance counts passing cases divided by all required cases, including pending, failed, blocked and stale cases. Do not average percentages across families or infer a percentage from completed phases.
- Until V01 reconciles the catalog and V02 defines the cases, report **unmeasured**. A missing case is a coverage gap. Record an explicit reason and owner review for any exclusion. Never discard a failing case to raise the score.
- Status moves from open to mapped, implemented, owner-verified and accepted. Record blocked or failed work separately. A source review or release build cannot establish gameplay parity. Invalidate affected evidence after changes to code, assets, configuration, generation or protocol.
- Every phase requires the acceptance checks in its row, all relevant catalog entries mapped to cases, reviewed evidence, a clean build and no unresolved discrepancies. The rows list minimum checks. Expand them for every variant and edge case found. Keep the owner's existing workflow. Automated work covers source review and compilation. The owner runs gameplay comparisons and authorizes any additional test or benchmark runs.

## Baseline evidence

The installed 1.21.4 archive contains the following counts under `data/minecraft`. These are file counts in the base data, excluding nested optional packs. They are checkpoints for the inventory, not a passing score.

| Family | Count | Important distinction |
| --- | ---: | --- |
| Structure sets / definitions / templates | 20 / 34 / 1,201 | Placement, variants and individual pieces require separate checks |
| Template pools / processor lists | 188 / 40 | Include empty choices, fallback and processor order |
| Biomes / configured features / placed features | 65 / 204 / 238 | Biome IDs do not establish spawn or decoration behavior |
| Noise / density functions / noise settings / carvers | 60 / 35 / 7 / 4 | Include negative coordinates and dimension limits |
| Loot tables / recipes / advancements | 1,237 / 1,370 / 1,481 | Includes technical entries and recipe unlocks |
| Trial spawner definitions / enchantments / damage types | 28 / 42 / 49 | Check every configured entry and its consumers |

Local fork catalogs list 1,095 blocks, 45 block entity types, 1,385 item keys, 149 entity keys, 32 attributes, 52 game rules and 78 serverbound plus 156 clientbound packet entries. Reconcile these independently against the target in V01. See [the historical packet plan](packet-phases.md), [earlier gap list](missing-vanilla-1.21.4.md) and [generation limitations](terraform-generation.md). Earlier completion labels describe their own scopes.

### A — Establish the reference and fix shared foundations

| ID | Work | Minimum acceptance evidence |
| --- | --- | --- |
| V01 | Freeze the reference release, profile, pack order, registries, IDs, tags, properties, block states, command tree, packet states and save schemas | Versioned inventory with reference-only, fork-only, changed and matching entries. Every entry has an owner phase. Include optional pack deltas separately. |
| V02 | Define reproducible scenarios, fixtures and evidence format | Each inventory entry maps to success, rejection and boundary cases where applicable. Record seed, coordinates, inputs, time, difficulty, gamerules, players, expected output and permitted variability. |
| V03 | Define a Vanilla profile and separate Terraform, plugins, custom commands, server messages, optimizations and gameplay overrides | Compare first startup and effective values after restart. Check PvP, pushing, spawn caps, difficulty, view and simulation distance, hopper rates, sleep, tracking and despawn. Preserve existing operator configs. |
| V04 | Align tick scheduling, time, random sequences, world border, scheduled work and task order | Match tick order, pause, step, freeze, sprint, reload and catch-up behavior. Record tick-by-tick state in a controlled world. |
| V05 | Correct dimension bounds and chunk serialization | Cross-check registry, sections, light masks, heightmaps, biome palettes, build limits, logical height and sea level in every dimension. Check first join and transfer at height boundaries. |
| V06 | Match region, chunk, entity, POI, player and level persistence | Round-trip representative 1.21.4 worlds on copies. Compare typed NBT, components, UUIDs, pending ticks and inventories after unload, reconnect and shutdown. Identify supported import and migration boundaries. |
| V07 | Implement chunk tickets, generation stages, spawn chunks, simulation, force-load, lighting and neighbor propagation | Compare ticket transitions and unload timing. No ghost chunks, stale light, item duplication or writes into the wrong dimension during travel. |
| V08 | Complete data pack loading and registry lifecycle | Compare pack selection, dependency order, feature flags, tag replacement, reload rollback, functions, predicates, item modifiers, dynamic registries and client resynchronization. |

### B — Terrain and structures in all dimensions

| ID | Work | Minimum acceptance evidence |
| --- | --- | --- |
| V09 | Align seed derivation, random streams, climate sampling, noise routers and density evaluation | Compare sampled values at fixed coordinates, section boundaries and negative positions. Identify the first divergent stage for mismatched chunks. |
| V10 | Overworld surfaces, rivers, oceans, climate, mountains, caves, aquifers, ravines and blending | Compare block states, fluid levels, biome cells, heights and chunk seams across seeds, including old-to-new borders. |
| V11 | Features, ores, trees, vegetation, springs, geodes, fossils, monster rooms, wells, snow and ice | Reconcile placement modifiers and decoration order for all features. Compare complete decorated chunks generated in different orders. |
| V12 | Nether and End terrain, ceiling, lava, fungi, islands, void, chorus, biome distribution and presets | Compare full columns and biome transitions in each dimension. Cover default, flat, large biomes, amplified, single-biome, debug and custom world settings. |
| V13 | Structure starts, exclusion zones, frequency, biome eligibility, terrain adaptation, references and locate | Exercise every structure set and definition. Match exact starts, rotation, bounds, nearest result, tags, no-result cases and saved references. |
| V14 | General Jigsaw and template processing | Resolve named connectors, orientation, joint rules, placement priorities, weighted pools, fallback, projection, depth, rigid terrain, processors, collision boxes and cross-chunk pieces. Demonstrate with original small data packs and compare resulting piece graphs. |
| V15 | All Overworld structures and variants | Check villages including abandoned variants, outposts, mansions, pyramids, huts, igloos, trail ruins, treasure, shipwrecks, ocean ruins, monuments, mines, strongholds, ancient cities, trial chambers and ruined portals. Compare interiors, traps, inhabitants, containers and paths. |
| V16 | Nether and End structures | Cover fortress crossings, bastion variants, fossils, ruined portals, city towers, bridges and ships. Compare bounds, support, special spawns, loot, item frames and elytra placement. |

### C — Progression and simulation

| ID | Work | Minimum acceptance evidence |
| --- | --- | --- |
| V17 | Portal construction, ignition, validity, collapse, counterpart search, travel and cooldown | Compare both axes, incomplete frames, scale, border clamping, fallback, multiple links, entities, passengers, relog, broken returns and safe landing. |
| V18 | End progression | Check eye targeting, frame completion, platform, dragon phases, parts, crystals, breath, death XP, egg, credits, exit, gateway sequence and four-crystal resurrection. Persist fight state during each stage. |
| V19 | Trial chambers and archaeology | Check every trial spawner configuration, participant scaling, ominous conversion, projectiles, equipment, rewards, vault eligibility, cooldown, brushing, decay, loot and reconnect. |
| V20 | Loot engine, random sequences, conditions, functions and nested tables | Reconcile all tables and contexts including tool, attacker, luck, explosion, enchantments and component metadata. Verify deferred chest opening, stack splitting and single claims. |
| V21 | Entity lifecycle, attributes, metadata, passengers, leashes, trackers and removal | Per-type spawn, visibility, distance, dimension transfer, death, drops, despawn and save-load evidence with two viewers. |
| V22 | Natural spawning, spawners, reinforcement, pack sizes and caps | Compare valid surfaces, light, water, biome, structure overrides, distances, difficulty, player count, activation and spawner NBT. |
| V23 | AI, navigation, sensors, memory, targets and species behaviors | Cover every mob including aquatic, flying, hostile, neutral, passive and utility types. Check attack timing, obstacles, falling, swimming, breeding, taming and equipment. |
| V24 | Villagers, workstations, reputation, trades, iron golems, patrols, raids and special encounters | Compare daily schedules, curing, prices, restocking, POI ownership, raid waves, Wither, Warden, elder guardians and persistent boss events. |

### D — Player and block mechanics

| ID | Work | Minimum acceptance evidence |
| --- | --- | --- |
| V25 | Player movement, pose, collision, swimming, climbing, elytra, vehicles and corrections | Compare positions, velocity, reach, camera, fall state, player pushing, boats, minecarts, mounts, rails and dismounts under latency. |
| V26 | Survival, combat, damage sources, armor, shields, knockback, hunger, XP, potions and death | Check damage sequences, invulnerability, critical hits, exhaustion, regeneration, food chances, effect stacking, totems, drops, beds, anchors and respawn. |
| V27 | Item stacks, components, use actions, durability, cooldowns and projectiles | Cover every item including bows, tridents, rockets, rods, pearls, potions, eggs, bundles, buckets, armor stands, frames and spawn eggs. Compare inventory before and after use. |
| V28 | Recipes, recipe book, menus, workstations and enchantments | Reconcile recipes and enchantment providers. Check shift-click, drag, creative, offhand, crafting remainders, smithing, repairs, brewing, maps, trades and interrupted transactions. |
| V29 | Block states, shapes, placement, mining, support, tools and multi-block updates | Cover every legal state and transition, rotations, waterlogging, double blocks, doors, pistons, beds, signs, scaffolding and placement rollback. |
| V30 | Block entities, storage, logistics and interactive blocks | Check all block entity types including hoppers, dispensers, furnaces, crafters, paired chests, shulkers, banners, bells, campfires, beacons, sculk and jukeboxes. Compare simultaneous viewers and persistence. |
| V31 | Redstone and scheduled updates | Compare tick traces for dust order, quasi-connectivity, observers, comparators, repeaters, torches, piston chains, slime, honey, sensors, plates, rails and cross-chunk circuits. |
| V32 | Environment and random ticks | Compare fluid flow, mixing, water evaporation, fire spread, TNT, explosions, crops, bonemeal, weather, lightning, freezing, leaf decay and biome-specific effects. |

### E — Protocol, administration and release gates

| ID | Work | Minimum acceptance evidence |
| --- | --- | --- |
| V33 | Handshake, status, authentication, encryption integration, compression, configuration, transfer and reconnect | Check packet state, field order, negotiated features, registry sync, packs, cookies, disconnect reasons and stock-client compatibility using established implementations. |
| V34 | Complete play protocol in both directions | Map every packet to preconditions, side effects, valid alternatives, ordering and state transitions. Cover teleport confirmation, bundles, entity metadata, inventory revisions, world events, sounds, particles and resource packs. |
| V35 | Chat, signatures, filtering, teams, scoreboard, display slots, TAB, titles and boss bars | Compare two-player visibility, formatting, acknowledgements, permissions, locale, reconnect and cross-world transitions. |
| V36 | Commands, selectors, coordinates, predicates, execute chains, functions, scheduling, macros and storage | Diff syntax trees, argument types, suggestions, permission levels, return values, command blocks, output and error messages. |
| V37 | Advancements, triggers, rewards, statistics, recipes, maps, books, signs and player history | Map every criterion and statistic. Compare grants, revocation, visibility, discovery, map decorations, edits and saved progress. |
| V38 | Dedicated server operations and configuration | Check properties, game rules, permissions, allowlist, bans, idle handling, operator feedback, console, RCON, query, saves, shutdown, restart and accepted command-line options. |
| V39 | Integrated regression and recovery | Recheck historical bugs and complete survival progression on fresh and imported copies. Include multiple players, chunk-edge travel, disconnect during menu use, recovery, rollback and restart in all dimensions. |
| V40 | Independent reconciliation and release sign-off | Rebuild inventory against the pinned release. Reconcile all cases, unresolved reports and exclusions. Require reproducible build, release hash, owner evidence and zero open discrepancies. Publish counts and known limitations. |

## Execution and handoff

Use the listed order. V01–V08 establish shared contracts. V13–V14 precede structure-specific work. V05–V07 precede portal and persistence sign-off. V20 feeds back into V15–V19. V33–V38 feed back into earlier client-visible cases. Reopen dependent cases after a change. Continue independent implementation while owner verification is pending.

The first source review should trace [generator selection](../pumpkin-world/src/generation/mod.rs), [realm terrain](../pumpkin-world/src/generation/implementation/terraform/structures/realms.rs), [registry heights](../pumpkin-registry/src/lib.rs), [local connectors](../pumpkin-world/src/generation/implementation/terraform/structures/layout/jigsaw.rs), [portal transfer](../pumpkin/src/world/portals.rs) and [trial and loot handling](../pumpkin/src/world/structures.rs). Current examples include forced 24-section wire heights, a remembered portal counterpart, procedural height fields, local room graphs and simplified wave rewards. These are priority differences to resolve.

The ledger starts with one open example per phase. These 40 examples are not the final denominator. For each case, use the following record in the [evidence ledger](vanilla-evidence-1.21.4.csv). Split unrelated assertions into separate rows. Keep failed observations when rerunning a case. Summarize by the latest valid result per case ID on the release revision.

| Field | Required content |
| --- | --- |
| Identity | Stable case ID, phase, catalog entry and scenario |
| Setup | Reference version, fork commit, configuration, seed, position, dimension, player state and inputs |
| Comparison | Expected result, observed result and comparison rule fixed before observing results |
| Evidence | Status, owner, evidence location, discrepancy ID and recheck dependency |

For deterministic cases compare the complete relevant state at the same tick. For random behavior compare exact results when random streams can be aligned. Otherwise predeclare the distribution, sample size, confidence, tolerance and rejection rule. Never turn an unexplained deterministic mismatch into statistical noise. Compare semantic packet fields and ordering, normalizing only documented volatile values. Preserve the original evidence separately.

Minimum cross-cutting cases include seeds 0, 1, -1 and signed extremes, coordinates on both sides of chunk and region boundaries, build limits, all difficulties and game modes, single and multiple players, first generation, opposite exploration orders, unload, restart and reconnect. Apply combinations relevant to the feature and document omissions. Use a disposable copy for owner checks.
