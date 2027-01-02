# Missing Vanilla Gameplay Features (Minecraft 1.21.4)

This working backlog covers missing and partial Minecraft Java Edition **1.21.4** (protocol 769) features. The source review at `62bb9b5aa` provides the baseline. Gameplay verification is separate. The exclusions below apply only to the historical baseline. The [V01-V40 roadmap](vanilla-parity-1.21.4.md) supersedes them.
- Nether & End dimensions / portals
- World & structure generation
- Persistence of dropped item entities across restarts. Existing player inventories, containers and pending device outputs keep their current save rules.
- Advancements *(explicitly out of scope)*
- Phantom mobs and insomnia spawning. The protocol registry and phantom membrane brewing ingredient remain available.
- Village raids, Raid Omen triggers, waves, raid boss bars and victory rewards. Bad Omen remains an ordinary status effect. Villager trading, restocking, curing and natural iron golem spawning remain in scope.
- Commands explicitly excluded or removed (`/execute`, `/clone`, `/data`, `/locate`, `/restart`, `/pumpkin`, `/transfer`, `/me`, `/msg`, `/worldborder`, `/item`, `/loot`, `/recipe`, `/spreadplayers`, `/tag`, `/trigger`, `/attribute`, `/ride`, `/tick`, `/random`)

The separate local report `missing-enchantments-1.21.4.md` describes the original enchanting and repair backlog.

### Skyblock follow-up after 16.2

| Area | Implemented behavior | Owner gameplay checks pending |
|---|---|---|
| Dolphin’s Grace | Every 10 ticks, a player in `EntityPose::Swimming` (`0.4` eye height) or submerged sprinting (including waterlogged cells and 1-block-deep water) within 10 blocks of a living AI-enabled dolphin receives 100 ticks. Bubble columns are excluded from drowning. | Enter and leave range, swim in 1-block-deep water, stop swimming and compare waterlogged slabs/stairs/kelp. |
| Pufferfish | Successful consumption applies Nausea I and Hunger III for 15 seconds and Poison II for 60 seconds. | Cancel eating, consume once, then clear with milk. |
| Health Boost | Adds four maximum health points per level. Regeneration, food and instant healing honor the cap. Expiration and clearing clamp excess health. | Compare stronger and weaker applications, totem saves, milk and natural expiry. |
| Chest minecart | Existing 27-slot storage, drops and saves now support fill-dependent drag and block hopper transfers. The move event runs before commit and the cart and slots are revalidated. | Compare empty and full coasting, push and pull, two viewers, cancelled moves and destruction during transfer. |
| TNT minecart | Powered activator rails start an 80-tick fuse. Fire and explosions can shorten ignition. Flaming projectiles and fast impacts can detonate the cart. Blasts use the explosion event, power cap and TNT block damage setting and protect rails and supports. | Check chain reactions, cancellation, saved fuses and disabled carts. Off-rail fall physics and exact client fuse animation on late tracking remain outside this change. |
| Directional placement | Anvils turn clockwise. Doors choose a hinge from adjacent doors, obstruction and hit position. Stairs, slabs and trapdoors respect hit height. Pillars follow the clicked axis. Pistons, dispensers, droppers, barrels, crafters and observers use the view vector. Jigsaws use the clicked face. | Try four headings, high and low side clicks, vertical placement, both sides of a double door and anvil wear. |
| Wall attachments | Signs, hanging signs, banners, skulls, heads and coral fans resolve the shared item to a concrete block before collision, data copying and payment. New signs open the front editor. Vines, resin clumps and glow lichen select the support face. | Compare side and floor placement, hanging signs on ceilings and walls, colored banners and player head components. |
| Connected blocks | Recalculate stair corners and rail direction on neighbor changes. Ordinary rails can curve. Elevated connections update the lower rail when membership changes. Walls, panes, bars, gates and fences update their connections without resetting waterlogged fences. | Compare mixed stair materials, inverted steps, blocked corners, slopes built in both orders and straight wall runs. Complex powered junction switching and exact partial-shape support coverage remain unverified. |
| Container lids | Both chest halves receive viewer counts on opening and closing. Trapped chests update both redstone positions. Personal ender inventories share a lid at the same position. | Open either half, open with two players, disconnect, close the last viewer, then break one half during use. |
| Cart availability | [Seven independent switches](settings-1.21.4.md#minecart-switches) default to enabled. Disabled records remain dormant across saves. | Disable a loaded cart, save twice and re-enable. Verify inventory and timer continuity. |
| Mob intrinsic armor & gear wear | Intrinsic species armor (Zombie family `2.0`, Wither `4.0`, Magma Cube `size*3`, Killer Bunny `8.0`), worn mob armor durability wear/shatter with Unbreaking + `CSetEquipment`, and Protocol 769 component `13` (`minecraft:attribute_modifiers`) armor/toughness evaluation for players and mobs. | Hit armored zombies/skeletons until gear breaks, compare damage against unarmored zombies/withers, and test custom component `13` armor/hand items. |
| Warden sensing & toggle | Added projectile distraction vibrations, non-player living mob sensing/anger/melee/Sonic Boom, periodic `EntityPose::Sniffing` (6H×20V), 60s calm `EntityPose::Digging` burrowing (persistent/named exempt) and `[mob_ai] warden_ai_enabled` config kill-switch. | Throw snowballs near a Warden, let a mob walk nearby, test sniffing through a wall, observe 60s calm burrowing, and toggle `warden_ai_enabled = false`. |
| Llama cargo & Pig/Strider riding | Tamed llamas support 1–5 column (`3..=15` slot) `CHorseScreen` cargo menus, carpets in slot 1, dispenser chest equipping and death drops. Saddled pigs (`carrot_on_a_stick`, wear 7) and striders (`warped_fungus_on_a_stick`, wear 1, lava-walking) support riding, steering, right-click boost, `fishing_rod` break remainder and saddle persistence/drops. | Tame and chest a llama, store items/carpet, kill it to verify drops; saddle and boost a pig and a strider across lava until the stick breaks into a fishing rod. |
| Chunk `InhabitedTime` & aquatic/ambient spawns | Persisted `InhabitedTime` (`AtomicI64` in `ChunkData` / Anvil NBT, incremented on watched chunks) wired into vanilla `regional_difficulty_at`, plus `WaterCreatures`, `WaterAmbient` and `Ambient` (`bat`) natural spawn categories with `[spawn_limits]`/`[ticks_per]`/`[performance]` controls. | Verify natural fish/squid/dolphin/glow_squid/bat spawns by biome/depth/light and check regional difficulty scaling after chunk inhabit time accumulates. |
| Villager meeting walk | During vanilla meeting hours (`9000..12000`), idle adult villagers scan loaded chunks for nearby `bell` blocks (`±16H / ±4V`) and walk toward them before gossiping. | Place a bell near idle villagers, set time to `9000`, and verify they gather around the bell and exchange gossip. |

### Open Skyblock Edge-Case Backlog

Remaining minor vanilla 1.21.4 gaps inside Skyblock scope (source-reviewed; gameplay verification separate):

#### 16.2 — Block, plant and redstone edge cases

- [x] Pitcher crops now advance through ages 0–4 with natural ticks and bone meal. Ages 3 and 4 require both halves. Removing either half clears its partner under the same chunk lock.
- [x] Bone meal spreads glow lichen across supported faces and produces seagrass in source water, with coral and fans in warm oceans. Hand use and dispensers share the growth planner. Tall oak branches, occasional double-height mushrooms and moss elevation sampling extend the existing templates.
- [x] Ordinary rail junctions choose corners by redstone power, including updates from above and below. Connections use the union of collision faces for stair and other multipart supports.
- [x] Frosted ice runs random aging independently of scheduled ticks. Missing horizontal neighbors defer thaw decisions until the chunk is available. Existing light thresholds and adjacent ice aging remain in effect.
- [ ] Remaining approximations include exact world-generation templates, coral wall fans, per-block attachment exceptions and light from unloaded chunks. No missing chunk is generated for growth or thaw checks.

**Owner checks pending.** Grow a pitcher pod under a ceiling, clear the ceiling, fertilize the upper half and break either half. Compare a warm ocean with ordinary water. Toggle each orientation of a rail T-junction and inspect frosted ice at a chunk edge.

#### 16.3 — Item component behavior and client synchronization

- [x] Resolve stack patches at use time. Explicit removals suppress defaults. Unsupported nested NBT stacks still stay in `archived-slots.json`.
- [x] Replay the primed TNT cart status for a new viewer after spawn. The packet starts a local animation without a remaining-time field. Server timing and the original priming sound are unchanged.

| Component | Runtime behavior and limits |
| --- | --- |
| `food` | Check nutrition, saturation and permission to eat at full hunger at start and completion. Keep the existing use duration, effects and container return path. |
| `use_cooldown` | Apply the duration and optional shared group to food, thrown items and horns. Send the same group to the client. A player can have up to 256 active groups. |
| `damage_resistant` | Match the registered damage tag for dropped items. Apply fire and lava contact damage in loaded cells every ten ticks, staggered by entity. |
| `enchantable` | Use the stack value for enchanting rolls, bounded at 65,535. Existing target restrictions still apply. |
| `jukebox_playable` | Resolve registered keys or holder IDs from the held stack. Record inventory persistence and custom inline songs remain outside this change. |
| `debug_stick_state` | Creative operators at level 2 or higher select a property with left click and cycle it with right click. Sneaking reverses the order. Preserve per-block selections on the same stack. |

- [ ] **Client visual/animation timing:** Live client verification of late-tracking TNT minecart fuse animations, Totem/Elder Guardian visuals, Llama/Pig/Strider client sync and container lid counts.

#### 16.4 — World checkpoint consistency

- [x] Clean shutdown snapshots the final world files into the inactive slot. The atomic manifest update selects that generation and marks it clean together. Intentional offline edits remain supported.
- [x] Before publishing a checkpoint, compare the managed file set with the captured names. A changed file set aborts publication.
- [x] Recovery validates the source generation before restoring files, then checks the live file set and hashes before marking recovery complete. A failed verification leaves the running generation available for retry.
- [ ] Region chunks, player profiles and JSON sidecars remain separate files coordinated by the checkpoint manifest. Shutdown now incurs an additional snapshot pass. Crash recovery and clean restart still need owner verification.

- [ ] **Full Spigot Java plugin API compatibility:** Out of scope for the native Rust plugin bus.


---

## Delivery plan

Phase numbers below indicate implementation order. The numbered sections that follow group features by topic.

| Phase | Scope | Status |
| --- | --- | --- |
| 1 | Furnace family, explosion damage and block loot | Implemented, gameplay verification pending |
| 2 | Enchantment effects, anvil, grindstone and enchanted loot | Implemented, source review complete, gameplay verification pending |
| 3 | Workstations and interactive blocks including lecterns and campfires | Implemented, source review complete, gameplay verification pending |
| 4 | Items, directional shields, dispenser projectiles and combat | Implemented, source review complete, gameplay verification pending |
| 5 | Mob behavior, weather, lightning and potion triggers | Implemented, source review complete, gameplay verification pending |
| 6 | Trial Chambers mechanics | Skipped for Skyblock |
| 7 | Four administration commands | Implemented, source review complete, gameplay verification pending |
| 8 | Save safety and vanilla NBT compatibility | Implemented, source review complete, gameplay and recovery verification pending |
| 9 | Mob, fishing and trading rewards | Implemented for Skyblock, gameplay verification pending |
| 10 | Enchantments, projectiles and dispensers | Implemented for Skyblock, gameplay verification pending |
| 11 | Bees, archaeology and block drops | Implemented for Skyblock, independent review and gameplay verification pending |
| 12 | Weather and special mob behavior | Implemented for Skyblock, independent review and gameplay verification pending |
| 13 | Cross-chunk border lighting, Creative pick-block data, world-transfer parity and Skyblock Heavy Core | Implemented for Skyblock, independent review and gameplay verification pending |
| 14 | Vanilla compatibility and stabilization | Implemented for Skyblock, independent review and gameplay verification pending |
| 15 | Skyblock gameplay gaps and reliability | Implemented for Skyblock, gameplay verification pending |

### Phase 15 — Skyblock gameplay gaps and reliability

The plan excludes dropped-item persistence. A successful drop ends the transfer. Do not save, restore or replay a ground item on restart. Existing recovery for transfers that have not produced their output remains in scope. Checkboxes track implementation separately from gameplay verification.

#### High priority

- [x] 15.1 Apply worn armor and toughness to mob damage, including horse body armor and mace Breach.
- [x] 15.2 Review item loss and duplication during live inventory, container and drop transfers. Check rejected spawns, full destinations and concurrent clicks without adding ground-item persistence.
- [x] 15.3 Improve Java inventory NBT import for unsupported components while preserving source data and preventing duplicate imports.
- [x] 15.4 Review light propagation and cost across loaded chunk boundaries, including stacked farms and skylight changes. Source review complete, gameplay verification pending.

#### Medium priority

- [x] 15.5 Add villager reputation sharing and negative price adjustments. Review biome-dependent trades.
- [x] 15.6 Expand bone meal targets, tree shapes and grass or moss distribution.
- [x] 15.7 Implement tadpole metamorphosis and refine Warden and other special mob behavior.
- [x] 15.8 Extend dispenser equipment handling and validated entity data for spawn eggs and buckets.
- [x] 15.9 Refine spawn habitat, regional difficulty, iron golem placement and irrigation near unloaded chunks.

#### Low priority

- [x] 15.10 Review bee flight, Guardian beams, Sniffer timing, Allay delivery, component copying and styled names. Reconcile the remaining gaps.

#### 15.1 — Mob armor and damage

Natural head, chest, leg and foot equipment and the current horse body slot use the shared defense and toughness formula when `survival.vanilla_armor_formula` is enabled. Horse values come from `assets/items.json`. A stronger hit during hurt immunity applies armor to the excess raw damage. Player melee forwards mace Breach to mobs. Resistance applies after armor. Closed Shulkers retain their shell and arrow immunity, and wolves keep their separate armor absorption path.

The shared armor bypass list now includes cramming, flying into a wall, generic damage, dragon breath, stalagmites and damage outside the border. These sources also skip player armor wear. This change covers worn defense and toughness. It does not add intrinsic species armor, equipment durability for natural gear or custom armor attribute modifiers.

**Owner verification pending.** Compare identical hits on armored and unarmored skeletons, then equip and remove diamond horse armor. Compare Breach with an ordinary mace, falls with arrows, successive hits during immunity, open and closed Shulkers and armored wolves. Repeat with the formula disabled.

#### 15.2 — Live inventory, container and drop transfers

| Severity | Source finding and correction | Owner verification pending |
| --- | --- | --- |
| HIGH | Right-clicking a full matching stack could reduce the cursor to one. Transfers now subtract only the accepted quantity. Double-click collection also uses the remaining capacity. | Right-click a stack of 64 with 32 identical items on the cursor. Repeat with 63 and with a renamed item. Expect 32, 31 and 32 left on the cursor respectively. |
| HIGH | A middle drag could start in Creative and finish after a mode change. Recheck Creative at completion, discard empty drags and cancel interrupted selections. | Change to Survival between starting and finishing a Creative drag. Check that no slots are cloned. |
| HIGH | Player crafting consumed buckets and bottles. Player grids, tables and automatic crafters now share ingredient consumption. Empty containers replace depleted inputs. Extra containers from stacked inputs are delivered after committing the output. | Craft cake, then shift-craft with stacks of honey bottles. Count filled and empty containers with a full inventory and with a blocked output. |
| HIGH | A hopper or hopper minecart could accept items into an already detached inventory. Revalidate the exact menu under its lock and defer pickup if removal is in progress. Remove redundant post-break lookups that could affect a replacement furnace, barrel, dispenser, dropper or brewing stand. | Break and replace the block while two viewers interact with it. Destroy a hopper minecart during pickup. Count the original stacks and check the replacement separately. |
| HIGH | A rejected storage spill could lose a packed shulker box, ordinary container contents or vehicle cargo. Retry only rejected stacks in memory at their original block position. | Reach the item cap, break loaded containers, then free space before expiry. Check contents, component data and quantities, including one half of a double chest. |
| MEDIUM | An old despawn decision could remove a freshly merged stack. Recheck the age reset and retire the count under the pickup lock before removal. | Merge a fresh drop just before expiry with a hopper and a player nearby. Count the combined items once. |
| MEDIUM | Menu returns and failed refunds ignored matching stacks with space. Fill compatible stacks before using empty slots. Only the remainder can drop or enter the existing player input recovery path. | Close a menu with 12 items, room for 5 matching items and no empty slots. Under an item cap, free a slot and verify that exactly 7 return. |

**Runtime boundaries.** Broken-storage spills use a separate, unsaved queue. Every 20 device ticks the world attempts up to 16 entries in round-robin order, skipping unloaded chunks. Waiting entries expire after the configured `item_despawn_rate` in device ticks and disappear on shutdown. Successful drops and merges leave the queue. Ordinary ground items are never saved. The existing device output and player input recovery formats are unchanged. Source review does not verify live concurrent timing, plugin interactions or TPS.

#### 15.3 — Java block inventory migration

| Severity | Source finding and correction | Owner verification pending |
| --- | --- | --- |
| HIGH | An unsupported stack could suppress an entire chest, trapped chest, barrel or placed shulker box. Keep valid stacks at their original indices. Pair double chests before checking whether any stack survived. Leave the rejected stack in the original region archive. | Use a mixed chest across a chunk boundary with only unsupported items on one side. Compare positions, counts and components. Check that there are no substitutes in rejected slots. |
| HIGH | A failed conversion must not free a source slot for a second entry. Track occupied indices independently. Reject duplicate or out-of-range slots, conflicting component changes, repeated enchantment keys, legacy item payloads and locked containers. | Try duplicate slots with the rejected item first, a locked container and conflicting added/removed component keys. Check that existing fork records win. |
| HIGH | An interrupted import could resume with a missing or added region after publishing inventories. Record the sorted source names in `regions.json` before publication and compare both names and archived region bytes on retry. Keep the existing completion receipt and position checks. | Resume an interrupted import on a copy, first with a missing region and then with the original set. Empty a successfully imported chest and confirm that another launch does not refill it. |
| MEDIUM | Extend Java conversion and the protocol 769 slot codec together. Re-read each converted top-level stack with a component patch through the slot codec and compare type, count, patch bytes and end of input. | Inspect the eight component types below in ordinary and nested stacks. Compare a renamed, signed player head before and after moving it between containers and saving. |

**New component payloads.** `profile` (name, four-int UUID and a property list with optional signatures), `attribute_modifiers`, `food`, `use_cooldown`, `damage_resistant`, `enchantable`, `jukebox_playable` (registered song keys) and `debug_stick_state`. The conversion preserves supported data for storage and transport. Phase 16.3 documents runtime handling for these overrides. Unknown components, unsupported representations and unsupported nested contents leave the entire affected stack in the archive.

**Import boundaries.** `pumpkin-vanilla-1.21.4/archived-slots.json` lists failed source conversions by block coordinates, local slot, item ID and component keys. The list is diagnostic and may include positions already owned by the fork. It does not enumerate every structurally invalid or excluded container and cannot be replayed. The original region files hold the full source data. Hoppers, furnaces, brewing stands, dispensers, droppers and crafters remain all-or-nothing. Existing completed imports stay closed. This phase changes neither dropped-item persistence nor player profile migration.

#### 15.4 — Cross-chunk and stacked-farm lighting

| Severity | Source finding and correction | Owner verification pending |
| --- | --- | --- |
| HIGH | Partial-shape solid occluders (`*_slab`, `*_stairs`, `farmland`, `dirt_path`, `daylight_detector`, `stonecutter`, `enchanting_table`, `snow` layers) reported zero scalar opacity, letting full daylight pass straight through stacked farmland floors and bottom-slab mob-grinder roofs and skipping `CLightUpdate` on placement or removal. | Build a 3-layer stacked `farmland` crop tower and a bottom-slab-roofed mob grinder. Place and break slabs, stairs and farmland at noon and verify both F3 client light and server crop/spawner behavior, while confirming hidden floor lights under carpets still shine through. |
| MEDIUM | Four-cardinal chunk light builders missed diagonal 14-block light across chunk corners and served cached `CChunkData` packets built before adjacent chunks finished loading or after neighbor eviction. | Place a level-15 light source near a 4-chunk corner, reconnect, walk across view-distance boundaries so neighbor chunks load and unload, and verify seamless corner lighting without dark seams. |

**Architecture and boundaries.** `pumpkin-protocol/src/client/play/chunk_light.rs` and `pumpkin/src/world/lighting.rs` sample all eight loaded cardinal and diagonal neighbors under strictly `(x, z)`-sorted `OwnedRwLockReadGuard`s into a single distance-pruned 48×48 grid, tag `chunk_packet_cache` entries with their 9-bit loaded-neighborhood mask, and coalesce chunk load/unload border refreshes in `Level::take_light_changes`. `pumpkin-world/src/block/registry.rs` precomputes 6-face `STATE_FACE_OCCLUSION` bitmasks from unioned collision faces and shares the exact directional face-occlusion rules between `chunk_light.rs` packets and `frosted_ice.rs` server gameplay probes. Unloaded chunks beyond the loaded neighborhood remain treated as unlit/open boundaries until loaded.

#### 15.5 — Villager reputation and regional trades

The first payment now uses signed reputation. A successful player hit adds 25 minor negative points (cap 200). A lethal hit gives each living villager with sight of the victim within 16 blocks horizontally on each axis and 10 vertically 25 major negative points (cap 100, weight −5). Attribution covers direct and sweeping attacks, connected projectile owners, player-thrown instant damage effects (including lingering clouds), Riptide and Thorns. Environmental damage does not inherit a previous player's identity. With no demand or discounts, a base price of 20 and multiplier 0.05 becomes 22 after one hit. The price remains within the item's stack limit. The merchant rechecks a stale quote before charging either input.

A new cure keeps the original 100 permanent personal points and adds 25 temporary positive points. Existing saves retain permanent credit without retroactive temporary credit. Every 1,200 running ticks during idle or meeting time (0–1,999 and 9,000–11,999), visible adults within two blocks can exchange reports. Ten draws with replacement use absolute reputation before transfer loss. Repeated picks transfer once. Busy villagers skip the round. This schedule does not simulate walking to a village meeting point. Each villager meets at most one peer per round. Receivers keep the stronger value after transfer losses of 5 for temporary cure credit, 20 for hits or trades and 10 for kills. Permanent credit stays private. Every 24,000 running ticks temporary cure, hit and kill values fall by 1, 20 and 10 respectively. Trade credit retains the phase 14.8 restock rules. The new timers restart with the server. Dirty records flush every 40 ticks and on world saves.

**Origin and cures.** Newly spawned villagers and zombie villagers capture the section biome on admission. The mob save retains that origin before trading, and a cure copies it. Existing saved trade data takes precedence. A missing legacy origin uses the first loaded section, or plains when unknown. Fishermen retain their boat requests after moving. Snow and taiga use spruce, desert and jungle use jungle, savanna uses acacia, swamp uses dark oak and plains uses oak.

With professions enabled, new cures start with zero trade XP and use the nearest loaded workstation within five blocks on each horizontal axis and one below to two above. With no workstation they remain unemployed. Opening a menu rechecks the job until the first successful trade. Existing saved XP and locked professions are preserved. The client receives the variant, profession and level on tracking, opening and promotion.

**Optional regional trades.** Set `villager_trade_rebalance = true` under `[mob_ai]` in `features.toml` with professions enabled. The default is false. This Skyblock adaptation changes librarian books and armorer offers. It excludes structure maps and wandering trader changes. Offers derive from UUID, level and biome. Changing the setting regenerates the affected pools, retaining use and demand counters by slot.

| Origin | Master librarian | Regional armor |
| --- | --- | --- |
| Desert | Efficiency III | Thorns |
| Jungle | Unbreaking II | Chainmail, projectile protection and feather falling |
| Plains | Protection III | Protection |
| Savanna | Sharpness III | Discounted armor with binding curse |
| Snow | Silk Touch | Frost walker and aqua affinity |
| Swamp | Mending | Chainmail, respiration and depth strider |
| Taiga | Fortune II | Diamond armor exchanges and blast protection |

**Save compatibility.** Both versions use `pumpkin-villagers-v1.json`. The reader accepts sparse local `minor_positive`, `minor_negative` and `major_negative` fields and writes `positive`, `hurt` and `killed`. A saved boat takes precedence over a newly inferred biome. Death removes the merchant record during the next reputation save. Witness and meeting updates recheck health after visibility checks.

**Owner verification pending.** Move an untraded villager across sections, restart and inspect its first offers. Cure without a station, add a lectern, change it before trading, then confirm the job locks after payment. Compare both settings and all seven master books. Check a splash potion, a lingering cloud and a villager promotion with a second player watching. Compare offers for two players before and after a hit, after a witnessed kill and after a meeting behind a wall. Reopen the menu after each change. Restart and compare the stored prices and a relocated master fisherman's boat request.

#### 15.6 — Bone meal, trees and ground cover

Both hands and dispensers share the same growth planner. It checks the origin, border, loaded cells and support blocks before a grouped write. A failed plan does not debit the item. A valid sapling, azalea, mushroom or fungus use can spend one meal without a visible change on a failed growth roll. Droppers still transfer items.

| Area | Skyblock behavior |
| --- | --- |
| Trees | Species-specific height and crown ranges, branched acacia and cherry, rooted azalea, mangrove roots, hanging and planted propagules. Dark and pale oak require a square. Spruce and jungle support both single saplings and 2×2 giants. Giant spruce converts nearby exposed grass or dirt to podzol. |
| Clearance | Check all trunks and branches. Skip obstructed peripheral leaves. Compute new leaf distances along connected canopy blocks up to six steps from wood. Natural saplings use the same border and tree checks. |
| Grass | 128 bounded walks over adjacent turf with one-block steps. Choose flowers by destination section, use plains for missing biome data and occasionally extend short grass. |
| Moss | Normal and pale moss use exposed replaceable surfaces up or down one block. Preserve cave vines, air gaps and occupied planting cells. Normal patches mix carpets, grass and azaleas. Pale patches use pale carpet. |
| Other targets | Rooted dirt, pink petals, cave vines, twisting and weeping vines, big dripleaf, seagrass, live coral sea pickles, red and brown mushrooms, matching Nether fungi, both nylium types and netherrack beside nylium. |

**Source review.** Keep generated branches and leaves disjoint and deduplicate repeated walks. Preserve player-placed or waterlogged leaves in trunk paths. Reject blocked paired growth and limit vertical scans to the world bounds. Damage to paid stacks follows the phase 14.9 refund path.

**Limits.** Tree and mushroom shapes, decoration frequencies, biome flower palettes and moss patches are approximations. This pass does not implement every world-generation feature, underwater coral gardens, glow lichen spreading or pitcher crop growth.

**Owner verification pending.** Try a hand and a dispenser on the same targets. Obstruct a branch, grow a 2×2 spruce across a chunk edge and check that a rejected tree leaves all four saplings. Compare grass across a gap, moss on stone versus planks, hanging mangrove shoots, full pink petals, sea pickles on live coral and each fungus on matching and mismatched nylium.

#### 15.7 — Tadpole metamorphosis and special mob behavior

**Tadpoles.** After 24,000 active ticks, replace the tadpole with a persistent adult frog. Slime balls reduce the remaining time by ten percent, with a minimum of one tick. Tadpoles and frogs follow players holding slime balls. Store age even for tadpoles without bucket data. Use the warm and cold biome tags at conversion, with temperate as the fallback. Metadata slot 16 stays the tadpole bucket flag. A frog sends its own variant in slot 17 when tracked.

**Warden.** Darkness pulses every 120 active goal ticks for 260 ticks within 20 blocks, independent of combat targeting and the sonic boom toggle. Movement samples check sneaking, dampening surfaces and wool occlusion. An accepted vibration adds 35 anger and starts a 40-tick listening cooldown. A fresh player hit adds 100 anger. Cap anger at 150, decay one point per second and sync the highest value to viewers. The investigation target expires after 100 ticks.

A melee strike requires sight, has a 36-tick interval and disables a blocking shield for 100 ticks. The sonic attack charges for 34 ticks within 15 horizontal and 20 vertical blocks. Losing the target or leaving range cancels the charge. The attack crosses walls, bypasses armor, shield and protection enchantments and retains Resistance. Only nearby viewers receive beam particles.

**Source review**

| Severity | Risk | Change |
| --- | --- | --- |
| HIGH | Bucket capture and metamorphosis could both claim a mature tadpole. | Recheck identity, age, health, chunk and admission limits during a single registry replacement. Never wait for an animal lock inside that write lock. Retry a blocked conversion on a later tick. |
| MEDIUM | Hit credit persists across multiple movement samples. A single attack could generate repeated anger. | Track the last attacker and remaining hit timer. Separate impact credit from movement. |
| MEDIUM | Idle targeting skipped Darkness, Wither regeneration, witch healing and Enderman water avoidance. | Run these checks before acquisition throttling. Use loaded water cells and border-checked teleport destinations. |
| MEDIUM | A blind target lock could permit a normal strike through a wall. Protection reduced sonic damage. | Check melee sight separately and apply the sonic bypass from the project damage tags. |

**Limits.** Vibration sensing samples nearby players and does not reproduce the complete game-event, scent, projectile, burrowing or non-player target system. The conversion uses a new entity identity. A missing biome override uses temperate. Region and inventory saves remain separate transactions.

**Owner verification pending.** Capture and release a nearly mature tadpole, feed it, observe the variant in warm and cold sections and reconnect after saving. Try simultaneous capture at maturity and a full chunk. Compare walking, sneaking, wool floors and a wool wall. Check idle Darkness with sonic attacks disabled, a blocked melee hit, charge cancellation and a through-wall sonic hit. Observe an injured idle Wither and witch and a submerged idle Enderman.

#### 15.8 — Dispenser equipment and validated spawn data

**Equipment.** Dispensers preserve a single stack with its components. Adult tamed wolves can receive wolf armor. Adult tamed donkeys and mules can receive a chest without losing the saddle. Horse saddles and body armor update tracked equipment immediately. A horse inventory that is open blocks the change and returns the item through dispenser recovery. Droppers continue to use the transfer path.

Zombies, zombie villagers, husks, drowned, zombified piglins, skeletons, strays, bogged, wither skeletons, piglins and piglin brutes accept wearable head, chest, leg and foot items in empty slots. Natural equipment takes precedence at insertion. Saved equipment reserves its slots before the next natural roll. Worn armor contributes to defense and toughness when the vanilla armor formula is enabled. The normal death path handles equipped items and the vanishing curse. No dropped-item persistence was added.

**Egg and bucket data.** Both player and dispenser paths check the actual item species, recognized fields and ranges before admission. The existing flat NBT limit and component checks still apply. No passengers, custom inventories or arbitrary command data are accepted.

| Species | Additional accepted data |
| --- | --- |
| Salmon | Lowercase `type` with `small`, `medium` or `large`. Recapture preserves the size. |
| Frog | Lowercase `variant` with temperate, warm or cold names, optionally prefixed with `minecraft:`. |
| Horse | Integer `Variant` with coat 0–6 and markings 0–4 in the next byte. |
| Parrot and rabbit | Integer `Variant` 0–4 for parrots and `RabbitType` 0–5 for rabbits. |
| Mooshroom | String `Type` with red or brown. |
| Zombie family | Byte `IsBaby` 0 or 1 for zombies, husks, drowned, zombie villagers and zombified piglins. |
| Tadpole | Integer `Age` between 0 and 24,000 inclusive. |

**Source review**

| Severity | Risk | Change |
| --- | --- | --- |
| HIGH | Replacing a pack inventory while a viewer has the old menu could detach a live saddle. | Hold the animal and ride locks, reject open storage and move the saddle exactly once. |
| HIGH | A new natural equipment roll could overlap saved armor and count both pieces. | Reserve restored slots at construction and reuse the same gear for tracking, defense and drops. |
| MEDIUM | Creature variants use different metadata indices. A common slot overwrites horse or parrot flags. | Select the metadata slot by species and restore salmon and baby zombie dimensions from base dimensions. |
| MEDIUM | A payload could describe an incompatible species or value. | Validate the item suffix and species, reject conflicting component additions and removals, and check variant ranges before publication. |

**Limits and owner checks.** No new llama cargo menu, pig or strider riding, or arbitrary equipment component parser is included. Compare hand and dispenser spawning with valid and invalid data. Capture a sized salmon, release it into an existing source, save and reconnect. Compare zombie armor before and after a restart and check drops. Try a wolf, an occupied equipment slot and a saddled donkey with the menu both open and closed. Repeat with a dropper.

#### 15.9 — Spawn habitat, regional difficulty, iron golem placement and chunk-edge irrigation

**Natural spawn habitat.** Natural surface spawning now validates full-top-face spawnable floors (`is_spawnable_surface`, excluding bedrock, barriers, glass, leaves, ice, scaffolding, magma blocks, bottom slabs, upright stairs and redstone blocks) under a single chunk read lock per attempt, together with sky-exposure tracking above the column. Section biomes (`World::biome_name_at`) select habitat pools: `mushroom_fields` suppresses hostiles and spawns `mooshroom` on `mycelium`; `desert` converts 80% of open-sky zombies to `husk` and spawns `rabbit`; snowy/frozen biomes convert 80% of open-sky skeletons to `stray` and spawn `rabbit`/`polar_bear` (plus `wolf`/`fox` in groves and snowy taigas); `swamp`/`mangrove_swamp` add `frog`, `bogged` and moon-brightness-gated `slime` at `y = 51..=69` with light `<= 7`; jungles, savannas and taigas include their species alongside standard overworld hostiles (`spider`, `zombie`, `zombie_villager`, `skeleton`, `creeper`, `enderman`, `witch`).

**Regional difficulty.** `World::regional_difficulty` computes the vanilla 1.21.4 `special_multiplier` (`0.0..=1.0`) from difficulty, `time_of_day` and moon phase (with `chunk_inhabited = 0` since `ChunkData` does not persist inhabited time). `drops::equipment` scales natural mob armor probability (`0.15 * special_multiplier`) and deterministic starter enchantments (`0.25 * special_multiplier` on main-hand weapons, `0.5 * special_multiplier` on armor pieces) from this value, and `pumpkin-mobs-v1.json` persists `regional_difficulty` so natural equipment stays identical across restarts regardless of later day or moon-phase changes.

**Iron golem placement.** `tick_villages` now runs up to 10 random attempts inside the vanilla `17×13×17` (`±8` horizontal, `±6` vertical) box around a 3-villager cluster, scanning downward per column under a single chunk read lock without loading unwatched chunks. `spawn_space` allows still and flowing water (still rejecting lava and solid collisions) for iron golems so roofed and water-stream Skyblock iron farms work reliably.

**Chunk-edge irrigation.** `farmland::irrigated` checks `World::rains_at(pos.up())` during rain so arid biomes do not hydrate from rain, and scans the 1–4 chunks intersecting the 9×9 water radius without allocating a map. When no loaded water is found but at least one chunk in that radius is unloaded, it returns `Irrigation::Unknown` and leaves moisture untouched rather than drying out or reverting border farmland (obstructed farmland still turns to dirt).

**Limits and owner checks.** Per-chunk inhabited time and aquatic/ambient natural spawn categories are not added. Test natural spawns on cobblestone/slabs/mycelium/desert/swamp/snow platforms, compare armored/enchanted mobs at day 0 versus day 30+ full moon on Hard, test a roofed water-stream iron farm, and verify chunk-border farmland moisture across neighbor chunk unload and desert rain.

#### 15.10 — Bee flight, Guardian beams, Sniffer timing, Allay delivery, component copying, styled names and documentation reconciliation

**Bees.** `shelter` now checks `World::rains_at` during rain so bees in arid biomes keep foraging. `bee_step` and `MobEntity::send_state` sync bee flags (`HAS_NECTAR` `0x08`, `HAS_STUNG` `0x04` at metadata `17`) and `ANGER_TIME` (metadata `18`). Stinging a Survival player inflicts difficulty-scaled Poison (10s Normal, 18s Hard), sets `stung_ticks`, clears anger and kills the bee ~55s later. Flower search uses an O(1) `FLOWER_BLOCK_IDS` table batched over loaded chunks within `±6` horizontal and `-3..=2` vertical without loading chunks, and nectar-bearing bees fertilize up to 10 crops below them per trip.

**Guardian and Elder Guardian.** An already-locked Guardian beam stays locked when the target moves within 3 blocks as long as sight and 16-block range hold, and firing resets both `beam` and `timer`. Elder Guardian Mining Fatigue pulses skip players already holding Mining Fatigue III for `>= 60s` and emit `CGameEvent::PlayElderGuardianMobAppearance`.

**Sniffer.** Navigation stays cancelled throughout the entire sniffing/digging/rising sequence (`left > 0`), mid-dig terrain validation stops after the seed drops (`41..140`), and dug seeds spawn in front of the Sniffer's head when unobstructed.

**Allay.** Playing a note block (`note_block::play_note`) notifies nearby living Allays within 16 blocks for 600 ticks (`liked_noteblock`). Allays prioritize delivering carried stacks to a loaded liked note block (supporting Skyblock Allay item sorters) before falling back to their owner, top up partial carried stacks up to `max_stack_size`, and allow any player with an empty main hand to retrieve the sample and cargo.

**Component copying and styled names.** Breaking a placed shulker box now preserves copied block components (`custom_name`, `lock`, `container_loot`) on the dropped shulker item across both active-container and unopened paths, and `hive::Contents::placed` restricts copied components to each block's 1.21.4 loot-table whitelist (`supports_copied_component`). `SpawnName` now accepts bounded nested `extra` components (max depth 4, max 32 nodes, max 1,024 UTF-8 bytes) across JSON objects/arrays and NBT `Tag::List` while still rejecting `clickEvent`, `hoverEvent`, selectors, scores and arbitrary fields.

**Reconciled limits and owner checks.** Full Spigot plugin API compatibility, per-chunk inhabited time, `name_tag` direct mob renaming and out-of-scope dimensions/structures/advancements/raids/phantoms/Trial Chambers remain excluded or deferred. Test bees in desert rain, bee crop pollination and stinging, Guardian close-range lock and Elder Guardian curse visual, Sniffer sniffing/digging interruption, Allay note-block sorters and partial-stack pickup, breaking a renamed shulker box, and spawning mobs from multi-part styled-name eggs/buckets.

### Phase 14 — Vanilla compatibility and stabilization

These checks cover the Skyblock scope above. A completed implementation still requires owner gameplay verification.

#### High priority

- [x] 14.1 Review item duplication risks across inventory operations. Source review complete, gameplay verification pending.
- [x] 14.2 Prevent item loss and reconcile inventory and cursor updates. Source review complete, gameplay verification pending.
- [x] 14.3 Check hopper and container transfers, including packed storage. Source review complete, gameplay verification pending.
- [x] 14.4 Check automatic pistons, sticky pistons and redstone timing. Source review complete, gameplay verification pending.
- [x] 14.5 Review automatic farms, harvesting and item collection. Source review complete, gameplay verification pending.
- [x] 14.6 Check data preservation across chunk loading and unloading. Source review complete, gameplay verification pending.

#### Medium priority

- [x] 14.7 Review mob spawn limits and AI. Source review complete, gameplay verification pending.
- [x] 14.8 Review villager trading and personal discounts. Source review complete, gameplay verification pending.
- [x] 14.9 Check bone meal and crop growth. Source review complete, gameplay verification pending.
- [x] 14.10 Support custom entity NBT in dispenser spawn eggs and aquatic buckets. Source review complete, gameplay verification pending.
- [x] 14.11 Check ice melting and lighting calculations. Source review complete, gameplay verification pending.
- [x] 14.12 Cross-check enchantment and combat interactions. Source review complete, gameplay verification pending.

#### Low priority

- [x] 14.13 Persist command storage across restarts. Source review complete, gameplay verification pending.
- [x] 14.14 Reconcile reports and document remaining limitations. Source review complete, gameplay verification pending.

#### First pass on 14.1–14.3

| Severity | Source finding and action | Owner verification pending |
| --- | --- | --- |
| High | Dispensers used to publish an empty shulker box before filling it. Packed slots now accompany the block write and the first inventory accessor claims them once. | Dispense a loaded box against a running hopper. Check total counts, slots and item components after breaking it. |
| High | A rejected item ejection, primed TNT spawn or ordinary spawn egg/armor stand spawn could consume the reserved item. These paths now attempt to return it to the source and report failure. | Reach the applicable chunk cap, trigger once and compare source counts. Repeat below the cap. |
| Medium | Hopper discovery omitted shulker boxes. Both transfer directions now work through the existing move event. Planning and commit skip nested boxes and recheck both locations. | Try a colored box, a nested box followed by a valid stack, and a cancelled move. Check both inventories. |

#### Second pass on 14.1–14.3 and 14.6

| Severity | Source finding and action | Owner verification pending |
| --- | --- | --- |
| High | Crafter output and container remainders could disappear after an incomplete insertion and a failed ejection. Only the uninserted quantity goes to the retry queue. | Leave room for part of a recipe output, hit the item cap, restart and free capacity. Count all output and recipe remainders. |
| High | A refund could fail twice if the dispenser or dropper was removed or filled and no more item entities were allowed. The queue retains the failed ejection independently of the source. | Fill or remove the source, unload the chunk and reload it. Check quantity and components after the cap clears. |
| High | Aquatic buckets could place water without a mob. The expected block state and entity limits now gate both changes. Contention on the entity registry also returns the full bucket. | At the mob cap check that no water appears and the bucket stays full. With room for a mob, check for one mob, water and one empty bucket. |
| High | Failed dispenser projectile and vehicle spawns now refund the reserved item. Rejected golem and Wither construction restores removed parts and returns the head. A changed position receives a fallback item instead of being overwritten. | Exercise arrows, rockets, potions, boats, minecarts and each construction at the entity cap. Verify the inputs remain available exactly once. |

**Persistence and limits.** Keep `pumpkin-pending-outputs-v1.json` with the world and its checkpoint. The world retries up to 16 records every 20 ticks, only with the origin and target chunks loaded. Blocked records rotate to the back. The source position pauses new dispenser, dropper and crafter actions until its backlog clears. An unreadable queue pauses those actions globally and prevents overwriting that file. Retries eject into the world, even if a container has since appeared. Ordinary ground items after ejection still follow existing world persistence rules.

The broader inventory and chunk audits remain open. Direct player use of vehicles and projectiles, crash recovery and live checks were outside this dispenser pass. Section 14.10 covers supported spawn data.

#### Third pass on 14.1–14.6

| Severity | Source finding and change | Owner verification pending |
| --- | --- | --- |
| High | Held items, menu slots, cursor stacks and furnace results were debited even when a drop was rejected. Debit follows successful insertion or merging. A rejected furnace result leaves its XP ledger intact. | At the item cap try Q, Ctrl+Q, left/right outside clicks and furnace output drops. Count stacks and XP before and after freeing capacity. |
| High | Returning a closing menu input could fail with both inventory and ground capacity exhausted. The profile now retains it in `PumpkinPendingInputs`. With no menu open, one queued stack can return to an empty slot every 20 ticks. | Close a menu with a full inventory and item cap. Free a slot, then repeat across a reconnect. Check item components and count. |
| High | Chunk saves removed pending ticks from the live scheduler during disk I/O. A save now snapshots deadlines and keeps cancellations and deduplication active. Unload requires matching live and saved tick lists. | Schedule a harvest during a save, cancel it by removing the crop, reload and check for stale or duplicate operations. Also check a repeater crossing an unload boundary. |
| High | Break listeners could change a piston or the planned push. The break path rechecks the base after the callback. Movement with fragile blocks rebuilds its plan before writing. Piston heads must match the base type and direction. Height limits prevent pushing beyond the build area. | Rotate or remove the piston during the break callback. Change a destination and check that the old plan is abandoned. Check pushes at both vertical limits. |
| Medium | Shared viewers could receive stale slots after switching menus. Player, hopper and dispenser updates check the live menu and viewer before sending. Comparator updates include both halves of a double chest. | Open the same chest twice with two players, switch one viewer to another menu and transfer items via hopper. Check both comparator outputs. |

**Limits.** Full farm timing, plugin behavior and recovery still need gameplay checks. A queued profile refund requires player data saving to survive a restart.

#### Fourth pass on 14.1, 14.2 and 14.4–14.7

| Severity | Source finding and change | Owner verification pending |
| --- | --- | --- |
| High | Sequential piston writes could move an outdated source or overwrite a replacement at the destination. The base, head, moved blocks, free space and inspected attachments are checked under ordered chunk locks before the first write. Sticky retraction publishes the pulled block directly at the former head. | Push and pull across x/z chunk boundaries, including negative coordinates, mixed slime and honey, an obstructed branch and competing pistons. Count blocks before and after. |
| High | Multi-cell growth could overwrite a recently placed block or leave a partial plant. Cane, cactus, bamboo, kelp, fruit with its attached stem and sapling trees now check the observed states as a group. Aging and delayed survival checks also compare the original state. | Change the target during growth. Harvest the top in the same tick, then check the base, fruit stem and kelp tip. Repeat across a chunk edge. |
| High | Ordinary placement and egg spawning could precede payment. Entity admission failures could consume stands, frames, boats and minecarts. Reserve in the selected hand first, then refund only a real debit on failure. A changed hand is never overwritten. | Test main and offhand, Creative, world limits, a filled original slot and rejected spawns. Include a named item and a packed box. |
| High | Separate writes could leave an orphaned bed or door. Player placement now checks both destinations together. Block reads and writes enforce the overworld range of −64 through 319. | Occupy the second destination, place beds across chunk edges and try a door at Y=318 and Y=319. Check both cells and item count. |
| Medium | Sugar cane only accepted plain sand or dirt and literal water. It now uses the block tags for dirt and sand, the existing water-content check and frosted ice. | Compare grass, red sand and waterlogged neighbors. Remove the water and check the survival tick. |

**Boundaries.** `world/block_group.rs` locks loaded chunks in the same coordinate order as lighting. A changed observation or unavailable chunk aborts the grouped write. The server queues block updates before releasing the locks and runs neighbor callbacks afterward. Fragile blocks broken through cancellable events before a piston move are separate actions. A later cancellation cannot roll back an earlier break. This is an in-memory block change guarantee, not a crash recovery guarantee.

#### Fifth pass on 14.1–14.5

| Severity | Source finding and change | Owner verification pending |
| --- | --- | --- |
| High | Hand-launched tridents, bows, crossbows, firework rockets, thrown splash or lingering potions, experience bottles, ender pearls, wind charges, fire charges, snowballs and eggs were consumed even when the chunk entity cap rejected projectile admission. All four player projectile paths now reserve before spawning and refund real debits on rejection without wearing the launching weapon. | Reach the chunk entity cap and throw a Loyalty trident, ender pearl, splash potion, rocket, bow arrow and loaded crossbow. Verify every item and durability count remains intact. |
| High | Redstone pistons broke fragile blocks with `FORCE_STATE` and without `NOTIFY_NEIGHBORS`, leaving `attached_pumpkin_stem` and `attached_melon_stem` stuck pointing at air after the first harvest, preventing `kelp_plant` from reverting to a growing `kelp` tip, and skipping `on_state_replaced` on pushed shulker boxes. Fragile piston breaks now use `BlockFlags::NOTIFY_ALL` before rebuilding the move plan, and `breaks_on_push` covers shulker boxes, dripstone, amethyst buds/clusters, cocoa, nether wart, berries, torchflowers, pitcher crops, chorus, vines, mushrooms, flowers, candles and lanterns. | Build an observer-piston melon, pumpkin, kelp, dripstone and shulker-unloader farm and verify the second and third automatic harvests and full shulker slot preservation. |
| Medium | Hopper discovery and transfer planning omitted brewing stands, and brewing viewer updates bypassed `sync_shared_menu`. Hoppers now extract from bottle slots `0..=2` below, insert ingredients into slot `3` from above, and feed `blaze_powder` into slot `4` or single bottles (`potion`, `splash_potion`, `lingering_potion`, `glass_bottle`) into empty slots `0..=2` from the sides. | Run an automated hopper-fed brewing stand (top ingredient, side fuel and bottles, bottom output) with two open viewers. |

#### Phase 14.7 — Mob limits and targeting

| Severity | Failure | Change |
| --- | --- | --- |
| HIGH | Concurrent spawn attempts could use the same free slot. A spawner callback could also change the block or its configuration before insertion. | Recheck live nearby or category counts and chunk limits while holding the entity registry write lock. Revalidate the spawner, delay, species, activating players and placement after the callback. |
| HIGH | Reloading a saved mob or converting it could lose its spawner origin and bypass the configured XP restriction. | Persist the flag for supported records and carry it through curing and lightning conversions. Older records without the flag default to false. |
| MEDIUM | Wide mobs could intersect adjacent blocks or a fence below. A golem could appear inside a villager or above an empty island column. | Check the body volume, loaded terrain and occupied space. Try eight nearby golem columns and recheck living villagers and nearby golems before insertion. |
| MEDIUM | Lightning conversions could fail at a full chunk cap even though the old entity would leave. | Replace the original under the registry lock, crediting only its slot and enforcing the destination species limit. Release the leash and handle the saddle only after success. |
| MEDIUM | Repeated targeting cleared cached chase routes. A failed route search could retain stale waypoints. | Preserve a continuing chase, discard failed paths and clear movement when pursuit ends. Clear the creeper fuse on Peaceful. |
| MEDIUM | A nearby bystander could be treated as the last attacker. Idle Warden anger decay was unreachable. | Track the player ID during the hit credit window, expire it with the timer and run anger decay before the targeting interval filter. Proximity, sound and stare responses still apply independently. |

**Gameplay checks pending.** Compete for the final spawn slot, cancel or change a spawner during its event, then reload a spawner mob and check XP. Try a low ceiling, a fence and a small island with three villagers. Check conversions at both total and species caps. With two players, verify retaliation, obstacle pursuit, idle anger decay and a switch to Peaceful during a creeper fuse.

**Scope.** Player and terrain observations can change independently of the entity registry. Historical spawner origin cannot be reconstructed from older records. Lighting, habitat rules, golem placement and Warden behavior remain approximations.

#### Phase 14.8 — Villager trading and personal discounts

| Severity | Failure | Change |
| --- | --- | --- |
| HIGH | With professions and leveling disabled, each new menu had fresh stock. Two viewers could each buy the last unit. | Store the fallback farmer stock separately on the villager. Both modes check and record use under the shared trade lock. |
| HIGH | A result click could refresh a stale offer and charge the new price from a larger input stack without a second click. | Validate the displayed offer against the current player-specific quote before payment. If stock runs out or the quote changes, refresh without consuming inputs. |
| MEDIUM | Curing granted XP but did not remember the player. The client always received a zero special price. | Persist the curing UUID and individual trading scores. Apply the same adjustment to the offer packet, payment preview and final transaction. Refuse a cure when saving its record fails. |
| MEDIUM | Refresh could restore demand even when demand pricing was off, or keep stale offers after a profession change. | Use the same offer builder for opening, refreshing and committing. Compare item components, quantities, result, price and use limit. |
| MEDIUM | Rewinding time could repeat a restock. A failed save could leave newly available stock in memory. | Ignore earlier windows, restore affected records on a failed write and delay the retry. Advertise the configured restock flag. |

**Skyblock pricing.** Each player starts at zero with each villager. A cure grants the curing player 100 permanent points with that villager. Each successful trade adds two trading points up to 25. At restock, trading points fall by two per elapsed day with a known previous window. With restocking disabled, they do not decay. The first payment gets a reduction of `floor(points × multiplier)` after demand and before the stack clamp. The minimum payment is one. Secondary payments and results are unchanged. For example, a base price of 20 at multiplier 0.05 and zero demand costs 15 for the curing player and 20 for a new viewer.

**Limits.** Phase 15.5 extends these direct discounts with gossip and negative reputation. Raid rewards remain excluded. Existing saves cannot identify earlier cures. A villager record, the world entity file and player inventory are separate saves. A crash between writes can still leave them inconsistent.

**Gameplay checks pending.** Compare two players before and after a cure, including after restart. Verify the first and second payments on a librarian book. Leave both menus open across a restock with excess payment in the slots. Race the last unit, reopen a sold-out fallback farmer and repeat with demand pricing disabled. Check that a failed save leaves the payment and output unchanged.

#### Phase 14.9 — Bone meal and crop growth

| Severity | Failure | Change |
| --- | --- | --- |
| HIGH | Hand fertilization charged the player before writing individual blocks. A competing edit could be overwritten or leave only part of a tree or tall plant. | Build a shared growth plan, verify observed cells under ordered chunk locks and write the whole group. Refund a paid use on rejection. Check the border before applying the plan. |
| HIGH | A delayed farmland tick unconditionally wrote dirt, even if the obstruction had gone away or another block occupied the cell. | Check both the soil and obstruction again at commit. Tilling also verifies the clicked soil and required clearance. |
| MEDIUM | Farmland never updated moisture. Natural growth ignored darkness, crop crowding and nearby farmland. Mature stems tried fruit placement every random tick. | Sample loaded water sources within four blocks at soil height and one block higher. Exposed rain also hydrates soil. Restore moisture to seven, dry one step at a time and preserve dry planted farmland. Use light and the surrounding 3×3 farmland for crop and stem rolls. |
| MEDIUM | The dispenser recognized only a few crops. Sneaking bypassed hand fertilization and bamboo saplings could be treated as trees. | Share the hand and dispenser planner for supported crops, grass, moss, flowers, trees, bamboo and kelp. Keep the dropper on its item-transfer path. Return rejected dispenser uses through the existing storage recovery path. |
| MEDIUM | Single dark or pale oak saplings could become trees. Natural leaves started with the default distance. Bamboo stopped at 14 and ignored its terminal stage. | Require a 2×2 base for dark and pale oak, check trunk clearance and set leaf distance. Respect the bamboo terminal stage and a height ceiling of 16. |
| MEDIUM | Crop placement inherited a permissive default. Nether wart and torchflower lacked growth handlers. Cocoa placement ignored the clicked face. | Validate planting substrate, grow wart on soul sand without bone meal, advance torchflower to its flower block and face cocoa toward jungle wood. |
| MEDIUM | Iron hoes were missing from the item registry. Tilling skipped tool wear and converted coarse or rooted dirt directly to farmland. | Register iron hoes, apply wear to the matching hand after successful tilling and convert coarse or rooted dirt to ordinary dirt first. Rooted dirt also attempts a hanging roots drop. |

**Consumption.** A valid sapling use has a 45% chance to attempt advancement. Beetroot divides a random two-to-five increment by three using integer division. Both can consume one meal without a visible change. A rejected plan, a mature ordinary crop or a failed double-flower item spawn does not charge a paid use. Creative use does not debit a stack.

**Gameplay checks pending.** Compare both hands, sneaking and dispensers at a chunk boundary. Obstruct a trunk or the upper half of grass during use. Compare dry and irrigated rows, dense plots, a dark enclosure and artificial light. Remove the obstruction before a scheduled farmland tick. Check stem harvest and reattachment, bamboo at its terminal stage, kelp with a blocked tip, cocoa support loss, wart on soul sand and iron hoe durability in both hands.

**Scope.** Phase 15.6 expands tree shapes, grass and moss scatter and fertilization targets. Unloaded neighboring chunks are excluded from irrigation and indirect skylight searches. Not every fertilizable block or biome-specific growth feature is implemented. Grouped writes protect in-memory block changes. Inventory, dropped entities and block saves do not form a single crash-safe transaction.

#### Phase 14.10 — Spawn egg and aquatic bucket custom entity NBT

| Severity | Failure | Change |
| --- | --- | --- |
| MEDIUM | Dispenser and hand-used spawn eggs and aquatic buckets dropped or ignored `custom_name` (component `5`), `entity_data` (component `47`) and `bucket_entity_data` (component `48`), and emptying an aquatic bucket into an existing water source failed to spawn the mob because the block state did not change. | Added `entity/mob/spawn_data.rs` (`SpawnTraits`, `SpawnName`, `from_item`, `bucket_stack`) and `World::place_aquatic_bucket` (gating water and mob admission together under chunk + `entities.try_write()` locks, including into existing water sources). Wired both dispenser and hand spawn eggs, hand aquatic/powder-snow buckets and live aquatic mob scooping with `water_bucket`. |
| MEDIUM | Survival-captured vanilla `axolotl_bucket` (`HuntingCooldown`) and `tadpole_bucket` (`Age`) payloads failed strict tag validation, and persisted tadpoles with non-zero `Age` could be skipped on reload or collide with `FromBucket` metadata index `16`. | Validated and round-tripped `HuntingCooldown` for axolotls and `Age` for tadpoles, allowed `tadpole` non-zero `Age` in `pumpkin-mobs-v1.json`, and excluded `tadpole` from `AgeableMob` baby metadata `16`. Unsupported entity payloads keep the item intact in both dispensers (`BlockDispenserFail`) and player hands. |

**Gameplay checks pending.** Rename and customize spawn eggs and aquatic buckets (`axolotl`, `tropical_fish`, `pufferfish`, `tadpole`, `cod`, `salmon`, colored/sheared `sheep`, powered `creeper`, `NoAI`/`Silent`/`Glowing`/`NoGravity`/`Invulnerable`), dispense and hand-place them into air and into an existing water source, scoop aquatic mobs back with a `water_bucket`, walk out of tracking range and back, restart the server, and test an unsupported payload (`Passengers` or mismatched `id`) at and below the chunk mob cap.

#### Phase 14.11 — Ice melting and lighting calculations

| Severity | Failure | Change |
| --- | --- | --- |
| HIGH | Breaking `minecraft:ice` in Survival without Silk Touch replaced the block with `air` instead of `water`, breaking starter Skyblock water generation. | `World::break_checked` now turns non-Silk-Touch, non-Creative player-broken `ice` into `water` whenever the loaded block below blocks motion or is liquid. |
| MEDIUM | `STATE_LIGHT_PROPS` assigned `opacity = 0` to `tinted_glass` (instead of `15`) and to `ice` and `frosted_ice` (instead of `1`), `minecraft:ice` and `minecraft:snow` lacked random-tick block-light melting, and `light_at_least` omitted target-cell attenuation, rain/thunder darkening and indirect horizontal skylight under overhangs. | Updated `STATE_LIGHT_PROPS` (`tinted_glass = 15`, translucent `ice`/`frosted_ice`/`bubble_column`/`powder_snow`/`cobweb`/`slime_block`/`honey_block` = `1`), registered `IceBlock` (melts to `water` at block light `>= 11`, never daylight) and `SnowLayerBlock` (melts to `air` at block light `>= 12`, never daylight), added `FrostedIce` random-tick fallback, upgraded `frosted_ice.rs` with weather darkening and bounded 3D indirect skylight, switched `daylight_detector.rs` to attenuated sky light + `replace_block_state`, gated `spawner.rs` hostile spawners and natural spawns on block light `0` and sky light `<= 7` (passive `>= 9`), and enabled random ticks on non-air homogeneous subchunks. |

**Gameplay checks pending.** Break starter `ice` over stone and over air with normal and Silk Touch pickaxes. Place torches at distances 2, 3 and 4 from `ice` and `snow` in daytime and nighttime. Test `tinted_glass` vs clear `glass` roofs over spawners, daylight detectors and multi-layer Skyblock crop platforms during clear, rain and thunder weather.

#### Phase 14.12 — Enchantment and combat cross-check

| Severity | Failure | Change |
| --- | --- | --- |
| HIGH | Piercing arrows dropped as recoverable items even when terminating inside their `(piercing + 1)`-th entity target, duplicating tipped arrows indefinitely. | Removed the terminal-hit Piercing drop exemption in `shots.rs`; arrows drop only when stopping on a block (`!hit`), while tridents remain recoverable after entity hits. |
| MEDIUM | Mace `Breach` multiplied raw damage against unarmored targets instead of reducing effective armor fraction; Critical hits triggered on upward jumps, mounted attacks or under Blindness; sprint-knockback did not clear sprinting; Axe shield-break skipped shield and axe durability wear; Riptide mob kills lacked player/Looting credit; Frost Walker could freeze occupied water cells or force-load neighbor chunks; Riptide/Channeling ignored biome rain rules. | Routed `Breach` through `mitigate_damage_with_breach` (`-0.15 * level` armor fraction), required `fall_distance > 0`, unmounted and no Blindness for Critical hits, cleared sprinting on `AttackType::Knockback`, applied shield and axe wear on shield disable, enforced `pvp.enabled` and Creative/Spectator invulnerability in `take_hit_with_breach`, recorded player/Looting credit on Riptide mob hits, gated Riptide/Channeling on non-loading `loaded_top_block` + `rains_at`, and skipped occupied or unloaded cells in Frost Walker. |

**Gameplay checks pending.** Compare Mace `Breach IV` against armored players and unarmored mobs, upward vs falling jumps, W-tap sprint-knockback, Axe shield breaks, Piercing crossbow tipped arrows across 1 and 2 mobs, Riptide kills on Breeze/Guardians, Riptide/Channeling in dry vs rainy biomes, and Frost Walker next to boats and swimming mobs.

#### Phase 14.13 — Command storage persistence

| Severity | Failure | Change |
| --- | --- | --- |
| MEDIUM | `WorldAdminState` (`pumpkin-admin-v1.json`) overwrote or deleted unreadable files on load failure, lacked `namespace:path` NBT command storage persistence, leaked `command_block_minecart` UUIDs on entity removal and did not replay command minecart metadata `14` after restart or viewer re-entry. | Made `WorldAdminState` fail-closed (`WorldAdminState::failed()`), added bounded `command_storage` (`namespace:path -> NbtCompound`, up to 4,096 entries / 64 KiB unnamed NBT each) inside checkpointed `pumpkin-admin-v1.json` with one-time read-only import of existing `<world>/data/command_storage_<namespace>.dat` files, replayed minecart command metadata `14` in `MobEntity::send_state`, and removed destroyed minecart entries in `World::remove_entity`. The `/data` command remains intentionally excluded. |

**Gameplay checks pending.** Configure a command block, structure block and command block minecart, restart the server, walk out of and back into entity tracking range, destroy the command minecart, verify `pumpkin-admin-v1.json` retention, and test startup with a vanilla `data/command_storage_minecraft.dat` file and with a deliberately corrupted `pumpkin-admin-v1.json`.

#### Phase 14.14 — Report reconciliation and remaining limitations

##### Phase 14 follow-up review

| Severity | Finding and correction |
| --- | --- |
| HIGH | The ice-break path referenced an unqualified `GameMode`, preventing compilation. Restrict water creation to eligible player modes and retain the Silk Touch check. |
| HIGH | An incomplete vanilla storage import could mark all namespaces as imported. Stage the full import before merging. Reject truncated compounds, duplicate normalized IDs, invalid lengths, excessive nesting and malformed biome records. Keep existing files on a failed load. |
| HIGH | A second daylight detector implementation could replace a block after it changed. Route placement, inversion and scheduled updates through the registered detector and compare the expected state before writing. |
| MEDIUM | Capturing an aquatic mob could lose name visibility, persistence and spawner XP provenance. Preserve those fields, capture current health and timers, and check registry identity before removal. Keep unsupported custom eggs out of species-only spawners. |
| MEDIUM | Tadpole age counted down and could clear the bucket flag. Count up independently of baby metadata. Decrease axolotl hunting cooldown on active ticks and save the remaining duration. |
| MEDIUM | Light probes repeatedly locked the same chunk and scanned the same sky column. Cache each visited column for one query, bound the reachable volume and charge empty-section attenuation only once. Skip unreachable sky thresholds. Check player distance before lighting and continue below unsuitable upper platforms. |
| MEDIUM | Frost Walker scanned world registries once per candidate. Collect nearby living and vehicle bounds once per movement update, then compare both water and headroom before freezing. Coalesce scheduled frost updates. |
| MEDIUM | Airborne or mounted sword swings could sweep. Restrict sweeping to unmounted grounded attacks. Exclude water and common climbable blocks from critical hits, and riding or gliding from mace smashes. |
| MEDIUM | Command minecart edits and replay used metadata slot 23. Use slot 14 for 1.21.4, replay on initial tracking and revalidate identity before storing edits. |
| LOW | The projectile release path kept an unnecessary mutable binding. Removed it and aligned the scope notes with the implementation. |

**Limits and checks.** The NBT reader accepts up to 64 levels and 262,144 tags per compound. Vanilla files are limited to 4 MiB compressed and 16 MiB inflated. Failed imports retry on a later load. The storage API does not add a player command. Supported entity payloads are restricted to validated fields and simple styled names. Phase 15.7 adds metamorphosis to the existing bucket age tracking. Lighting is a bounded local approximation. Entity bounds represent a snapshot during the movement update. Source and compilation checks do not measure TPS or replace gameplay and restart verification.

- Reconciled Phase 10's earlier note on spawn-egg and bucket NBT with Phase 14.10: supported entity traits and names now apply on both dispenser and hand paths, while unsupported entity payloads keep the egg or bucket intact instead of stripping data or ejecting custom eggs onto hazards.
- Synchronized `docs/missing-vanilla-1.21.4.md`, `memory.md`, `README.md` and `docs/settings-1.21.4.md` through Phase 14.
- **Remaining architectural approximations and pending verification:**
  - All Phases 1–5 and 7–14 changes have had static source review, `cargo check --offline -p pumpkin -j 3`, `rustfmt` and whitespace checks only; live in-game, crash-recovery and concurrency verification by the server owner and independent `GPT-6.2-sol` (`xhigh`) review remain pending.
  - Intentional Skyblock exclusions remain unchanged (Nether/End dimensions, natural world/structure generation, Phase 6 Trial Chambers, Village Raids, Phantoms, full Advancements catalog, and the 20 excluded commands including `/data`).
  - Phase 15.1 adds worn armor and toughness to mob damage. Tree shapes, grass/moss scatter, inter-villager gossip propagation, negative villager reputation and unloaded-chunk lighting/irrigation remain bounded approximations.

### Remaining work after the first review

The 33 reviewed fixes are separate from these 24 follow-up items. Phases 8–12 implement all 24 of them for Skyblock. Village raid detection, raid persistence and Phantom spawning are excluded. The checkboxes track implementation. Independent review for Phases 11–12 and gameplay checks remain pending.

#### Phase 8 — Save safety and vanilla NBT compatibility

- [x] Recover player, chunk and device records from the same committed save after interruption. Cover repeated saves, failed writes, interrupted transfers and recovery without item duplication.
- [x] Import existing Java 1.21.4 block inventories from chunk NBT. Preserve slot indices, counts, components and unsupported data. Define precedence over existing fork inventories and prevent duplicate imports.

##### Recovery contract

This fork uses one overworld. A startup baseline follows any requested migration. The configured player save interval also controls world checkpoints, with a minimum of one second. During a checkpoint the simulation waits, packet and command changes pause, and login, disconnect and chunk unloading cannot cross the commit. Each save includes profiles when enabled, active and cached region data, level metadata, block inventories, interactive devices and the other managed sidecars listed in `pumpkin-world/src/data/checkpoint.rs`. Disabling profile storage still allows world checkpoints but excludes current player changes.

The world directory contains `.pumpkin-checkpoints-v1/`. Two slots alternate. A successful atomic replacement of `session.json` publishes the new file list and SHA-256 digests. Failure keeps the preceding generation active. The server retries a failed periodic save after up to five seconds. A successful stop marks the session clean, allowing offline edits before the next launch.

On an interrupted session the next startup takes the world lock and verifies the entire committed generation before restoration. A damaged backup stops startup. Differing and newly created managed files go into an `interrupted-<uuid>` archive. A second interruption during restoration replays the same generation. Only managed names participate. **Changes after the last successful checkpoint can be rolled back**, including individual disconnect saves. Do not mix a recovered inventory with newer region files. Keep the checkpoint directory together with the world in backups.

Cursor stacks and returnable workstation or merchant inputs use `PumpkinPendingInputs` in the profile. Rejoining returns them through normal inventory handling, including normal drops if full. The player crafting grid already has inventory slots. Preview outputs, permanent container contents and vehicle cargo are excluded from the pending list. This mechanism does not add persistence for arbitrary ground item entities.

##### Source review

- **High risk** — A failed profile read previously allowed a default player to overwrite the original on disconnect. Login now stops on I/O, NBT or gzip validation errors. Missing files still allow new players. Unreadable villager records block trade menus and writes until the file is repaired and the server restarts.
- **High risk** — Player profiles and `level.dat` previously truncated the live file before compression finished. They now use a synced temporary file and rename. The same helper publishes interactive block, furnace, mob and villager JSON. Player saves serialize snapshot creation and writing for the same UUID.
- **High risk** — Failed player writes retain the latest snapshot in memory for retry at autosave, reconnect and shutdown. A reconnect cannot load an older inventory while the retry fails. Shutdown attempts remaining players after individual errors and reports incomplete saves. Pending memory alone cannot survive process loss.
- **High risk** — A failed region update or write used to disappear in the asynchronous result list. Disconnect cleanup could evict a chunk while the save was pending. The level now retains failed batches, marks them dirty and restores scheduled ticks. Only a successful unload can evict the same unwatched instance. Deferred regions flush before shutdown writes level metadata.
- **High risk** — Incremental Anvil writes now update a temporary copy of the region. Full Anvil and Linear rewrites also sync before rename. The reader rejects overlapping sectors, invalid offsets, truncated lengths and malformed palettes. Chunk sections use their stored Y value, including sparse and single-state sections.
- **Medium risk** — Allow disk space for two checkpoint copies, temporary region writes and any retained recovery or import archives. Unchanged files in the inactive slot are verified and reused. Hashing and copying can delay ticks on large worlds. No live timing has been measured.

##### One-time Java inventory import

The import is opt-in. Use a trusted Java 1.21.4 overworld copy with Anvil storage and set `PUMPKIN_IMPORT_VANILLA=1` for the first startup, before ordinary chunk saves can discard vanilla block entities. Leave it unset for normal operation. The importer runs under the world lock before login. Keep an independent backup of the whole world.

1. Read `region/r.*.*.mca` and preserve the original region bytes in `pumpkin-vanilla-1.21.4/` inside the world. A retry refuses a changed region if the archive already contains a different copy. Once `regions.json` exists, the source file list must also match.
2. Match each inventory to its chunk coordinates, block state and slot layout. Existing `pumpkin-furnaces-v1.json` entries win, including both positions of a double chest. Pair matching chest halves across chunk boundaries. Import barrels, shulker boxes, hoppers, furnace variants, brewing stands, dispensers, droppers and crafters.
3. Preserve slot indices, counts and supported protocol 769 patches. Conversion covers damage, unbreakable flags, normal and stored enchantments, names, lore, model data, potions, stew, books, trims, banners, fireworks, registry instruments, maps, lodestones, nested inventories, component removals and other payloads in `pumpkin/src/server/vanilla_components.rs`. Namespaced enchantments resolve against the short registry keys. Phase 15.3 preserves valid slots in mixed passive storage, records unconverted stacks in `archived-slots.json` and leaves the original region bytes intact. Duplicate slots invalidate the whole layout. Active devices require every stack to convert. Locked and unresolved loot containers are excluded. Furnace recipe names resolve to the active recipe counter keys. Remaining burn time is preserved. Without an explicit original duration, the display duration is estimated from the current fuel slot and is never shorter than the remaining burn time.
4. Validate the combined records with the normal loader, publish the inventory file, then write `pumpkin-vanilla-1.21.4/committed.json`. A completed import never repopulates emptied containers. A retry before the receipt uses the already published inventory positions.

The importer does not write vanilla block entities back into chunks. Unknown components are preserved in the source archive rather than converted to plain items. This is an inventory migration, not a general world converter. No tests, crash simulations or live imports were run. Gameplay verification should cover transfers in both directions across a save, a filled cursor, partial crafting, a full inventory, an interrupted restore, a failed region write, a cross-chunk double chest, unsupported data and a second launch after emptying an imported container.

#### Phase 9 — Rewards

- [x] Apply Looting to equipment drop tables.
- [x] Convert eligible meat drops when a mob dies burning.
- [x] Complete the fishing loot tables.
- [x] Complete villager trade pools, prices and progression.

**Scope and review notes**

- Natural gear is selected from the mob UUID and world difficulty. Each eligible piece rolls separately for a credited kill. Player-supplied gear stays on its existing return path. This approximates armor frequency without simulating regional difficulty. Fire damage, burning status and fire at the death position select cooked drops.
- Fishing weights use Luck of the Sea and active luck effects. Closed water removes treasure before the draw. Jungle variants add bamboo to junk. Only treasure equipment and books use the level 30 enchantment roll.
- Each of 13 professions has five tiers. A UUID selects up to two offers per tier. Prices use demand from restocks and the configured use cap. Shared stock, XP, demand and the last restock window persist. Older records start with zero demand. Offer indices from the old pools can point to different items until restock.
- Skyblock omits explorer maps with no destination and uses oak for boat purchases. Phase 14.8 adds direct player discounts. Biome-specific variants and reputation sharing between villagers remain outside this implementation.

| Severity | Source review finding and fix | Pending gameplay check |
| --- | --- | --- |
| High | A fixed one-item secondary debit would undercharge multi-item trades. The server checks both stacks, quantities, output and current stock before accepting a sale. Failed villager saves roll back the record. | Have two players attempt the last use. Check balances, including the second input, and reopen after restart. |
| Medium | A lethal enchanted hit could lose its fire state before rewards. Death now preserves the burn marker. | Compare normal kills, Fire Aspect, Flame and water extinguishing. |
| Low | Equipment from the junk pool could receive treasure enchantments. The rolls are now separate. | Compare worn junk rods and enchanted treasure rods in open water. |

#### Phase 10 — Enchantments and projectiles

- [x] Model Frost Walker ice aging with light and neighboring blocks.
- [x] Apply Bane of Arthropods through the normal Slowness effect.
- [x] Refine Riptide movement and collision timing.
- [x] Implement firework blast damage and falloff.
- [x] Complete remaining dispenser behaviors and projectile spread for the Skyblock scope below.
- [x] Support inline goat horn instruments alongside registry references.

**Implementation and review**

- Frosted ice advances through ages 0–3. Scheduled and random ticks consider adjacent ice, weather-adjusted daylight (including bounded indirect horizontal skylight across loaded chunks) and nearby block-light sources (refined in Phase 14.11). Bane applies Slowness IV to eligible targets using the active effect map.
- Riptide adds launch momentum, checks overhead clearance and tracks the first living target along the movement segment for up to 20 ticks. The spin ends on collision and rejects long position jumps. Ground lift uses velocity and depends on client movement updates.
- Firework stars control blast strength. Rockets without stars do no blast damage. Damage falls with distance within five blocks and checks cover, player eligibility and PvP. An attached rider takes the direct hit. Rockets do not destroy blocks.
- Dispensers use different spread for ordinary shots, bottles and fire charges. Added player and armor stand equipment, tame horse equipment, sheep and hive shearing, bottle filling, mud, powder snow, aquatic buckets, spawn eggs, armor stands, shulker boxes, boats and minecarts. Flint and steel can relight dry campfires and candles. Failed bone meal attempts keep the item. Droppers bypass these actions.
- Inline instruments support a sound reference or an embedded sound event, duration, range and an NBT description. Runtime limits are 72,000 ticks and 4,096 blocks. The component layout follows the [1.21.4 protocol schema](https://github.com/PrismarineJS/minecraft-data/blob/master/data/pc/1.21.4/protocol.json).
- A dispenser can supply the final carved pumpkin or Wither skeleton skull for a snow golem, iron golem or Wither. The server checks the shape and difficulty before consuming blocks. Each removal compares the original state. If a concurrent edit prevents completion, the server attempts to restore removed blocks.
- Limits include equipment for arbitrary hostile mobs. Phase 14.10 adds validated custom entity data for spawn eggs and aquatic buckets while keeping unsupported payloads intact; decorated boxes with extra non-container patches are ejected intact. Phantom remains excluded.

| Severity | Source review and mitigation | Pending gameplay check |
| --- | --- | --- |
| High | Explosive fireworks must honor plugin cancellation before damage or explosion status. A cancelled rocket is removed without a blast. | Cancel the pre-explosion event for a starred rocket and check nearby health. |
| High | A packed box could lose contents if treated like an empty block. Decode before placement, check the live container and release contents once if storage is no longer available. | Dispense a full box while a hopper is active. Break it and count all items. |
| Medium | A point sample could miss a fast crossing. Riptide and explosive rockets now check the segment between positions. | Cross two targets and repeat behind cover. Compare PvP on and off. |
| Medium | Inline instruments were rejected by the slot decoder. It now reads the nested holder and bounded description. | Move an inline horn between slots, reconnect and compare cooldown and audible range. |
| Low | A standalone Bane timer ignored existing effects. Stronger and longer equivalent effects now survive reapplication. | Compare ordinary attacks and Bane hits against spiders. |

#### Phase 11 — Bees, archaeology and block drops

- [x] Preserve complete hive occupant NBT.
- [x] Transport occupants in Silk Touch hive drops and restore them on placement.
- [x] Refine bee flight, weather and return behavior.
- [x] Resolve dynamic decorated pot drops.
- [x] Copy block state and components according to loot functions.
- [x] Read brushable block NBT and use structure-specific archaeology loot.
- [x] Decay interrupted brushing progress gradually.

**Implementation and self-review notes**

- **Hives and bees:** `pumpkin/src/block/interactive/hive.rs`, `interactive.rs`, `entity/animals.rs`, `entity/persistence.rs` and `pumpkin-protocol/src/codec/slot.rs` preserve raw occupant NBT (`entity_data`, `ticks_in_hive`, `min_ticks_in_hive`, `InLove`, `HivePos`, `FlowerPos`, `Health`, `Age`, `HasNectar`). Silk Touch breaks capture bees (component `64`) and `honey_level` (component `63`) under the block write lock (`write_block_state`) and clear released bees only after encoding succeeds; placement restores them atomically via `place_with_contents`. Bees seek shelter at night or in rain, hover over flowers for pollination, remember home hives and gate flower/hive lookups on `loaded_state` to avoid loading unwatched chunks.
- **Block loot, components and decorated pots:** `pumpkin-data/build/block.rs`, `pumpkin-util/src/loot_table.rs` and `pumpkin/src/block/mod.rs` wire `CopyState`, `CopyComponents` and `Dynamic("minecraft:sherds")` end-to-end. Component storage on placement is restricted to blocks that actually copy components so named ordinary blocks, slabs and spawners do not pollute `pumpkin-interactive-v1.json`. Decorated pots broadcast `CBlockEntityData` sherds on placement and chunk load, shatter into sherds on projectiles or `#minecraft:breaks_decorated_pots` tools without Silk Touch, and preserve `pot_decorations` otherwise.
- **Archaeology and gradual brushing:** `pumpkin/src/block/interactive/archaeology.rs` and `entity/use_item.rs` store shared `Brush` progress in `World::devices`, parse `block_entity_data` (component `49`) and Java 1.21.4 `vanilla_import` block entities (`brushable_block`, `beehive`, `decorated_pot`) for `LootTable`, `LootTableSeed` and `item`, and evaluate weighted vanilla 1.21.4 structure tables (`desert_well`, `desert_pyramid`, `ocean_ruin_cold`, `ocean_ruin_warm`, `trail_ruins_common`, `trail_ruins_rare`) with biome fallback. Interrupted brushing retains progress for 40 ticks before decaying by 2 strokes every 4 ticks in `tick_devices`.
- **Verification & limits:** `cargo check --offline -p pumpkin -j 3` (only pre-existing `tauri-winres` manifest warning), `rustfmt --edition 2024 --config skip_children=true --check` and `git diff --check` passed. Independent `GPT-6.2-sol` (`xhigh`) review and live in-game verification remain pending. Check Silk Touch hive transport with 1, 3, 4 and 16 bees, night/rain shelter, decorated pot sherd visuals and breaking, concurrent two-player brushing, gradual dust decay after interruption and Java NBT import of brushable blocks.

#### Phase 12 — Weather and special mobs

- [x] Check biome precipitation before natural lightning.
- [x] Preserve applicable mob properties during lightning transformations.
- [x] Match Guardian beam damage.
- [x] Match Sniffer dig timing.
- [x] Make Allays throw deliveries toward their owner.

**Implementation and self-review notes**

- **Biome precipitation & lightning:** `pumpkin-registry/src/biome.rs` (`Biome::rains`) and `pumpkin-registry/src/lib.rs` (`SyncedRegistry::biome_rains`) check `has_precipitation && temperature >= 0.15`. `pumpkin/src/world/storm.rs` gates both `exposed_rod` candidates and final natural strike targets on `rains_at(target.up())` (defaulting to raining when no biome override is set for the Overworld chunk).
- **Lightning transformations:** `pumpkin/src/entity/special.rs` guards `Pig -> Zombified Piglin` and `Villager -> Witch` conversions with an atomic `variant.swap(true)` (rolled back if `spawn_entity` fails) and transfers rotation, velocity, `invulnerable`, proportional health, active status effects, burning/player-hit/Looting markers, leash state, baby pig age + baby metadata (`16`) for baby Zombified Piglins, and drops a saddled pig's saddle instead of deleting it.
- **Guardian beam damage:** `pumpkin/src/entity/survival.rs` includes `DamageType::INDIRECT_MAGIC` in `bypasses_armor`. `pumpkin/src/entity/special.rs` applies the vanilla two-component beam: `INDIRECT_MAGIC` (`1/1/3` for Guardian, `3/3/5` for Elder Guardian, bypassing armor and shields) followed by `MOB_ATTACK` (`scaled_damage(6.0 / 8.0)` -> `4/6/9` and `5/8/12` unarmored totals through `damage_after_cooldown`, reduced by armor and blockable by shields).
- **Sniffer dig timing:** `pumpkin/src/entity/special.rs` uses separate active-dig (`timer`: `200..=1` covering `SCENTING` 40t → `SNIFFING` 20t → `DIGGING` 120t with seed drop at tick 100 → `RISING` 20t → `IDLING`) and cooldown (`beam`: 9,600 ticks) counters, gating all terrain checks on `loaded_state` and aborting cleanly if the floor changes mid-dig.
- **Allay thrown deliveries:** `pumpkin/src/entity/item.rs` (`ItemEntity::throw_stack`) and `pumpkin/src/entity/special.rs` launch the carried stack toward the owner with an aimed arc, play `EntityAllayItemThrown`, and apply a 60-tick pickup cooldown (`special.timer = 60`) so the Allay does not immediately re-collect its own thrown item.
- **Verification & limits:** `cargo check --offline -p pumpkin -j 3` (only pre-existing `tauri-winres` manifest warning), `rustfmt --edition 2024 --config skip_children=true --check` and `git diff --check` passed. Independent `GPT-6.2-sol` (`xhigh`) review and live in-game verification remain pending. Check natural lightning in dry/snowy vs plains biomes, saddled/baby pig and villager lightning conversions, Guardian/Elder beam damage across difficulties with armor and shields, full Sniffer dig animation/cooldown/interruption, and Allay thrown delivery arc and pickup cooldown.

#### Phase 13 — Skyblock engine polish (lighting, pick-block NBT, world transfer and Heavy Core)

- [x] Propagate cross-chunk border light bleed (block light and sky light) across loaded cardinal neighbors.
- [x] Support Creative Ctrl+Middle-Click block entity data copying and round-trip placement for containers, hives, decorated pots, brushable blocks and copied-component blocks.
- [x] Align `teleport_world` `CRespawn` coordinate flooring, dimension, hashed seed and sea level with `respawn_player`.
- [x] Provide configurable Skyblock Heavy Core acquisition from player-killed Breeze mobs (`survival.skyblock_heavy_core_breeze_chance`, default `0.075`).

**Implementation and self-review notes**

- **Cross-chunk border light bleed:** `pumpkin-protocol/src/client/play/chunk_data.rs` adds `ChunkLightNeighbors`, `build_chunk_light_with_neighbors`, `chunk_light_packet_with_neighbors` and `CChunkData::with_extras_and_neighbors`. Empty void chunks without neighbor emitters retain the zero-BFS fast-path, while adjacent emitters or sky-lit borders seed cardinal chunk edges before 3D BFS. `pumpkin/src/world/mod.rs` and `pumpkin/src/net/world_admin.rs` lock the center chunk and loaded cardinal neighbors in strictly sorted `(x, z)` order via non-loading `try_get_chunk` to prevent lock-order deadlocks and accidental chunk loads; block edits within 14 blocks of a chunk border dirty affected loaded neighbors and invalidate their cached chunk packets.
- **Creative pick-block & round-trip placement:** `pumpkin/src/net/packet/play.rs` (`handle_pick_item_from_block` with `include_data == true` in Creative) copies container contents (component `62`, slicing only the clicked half of double chests), hive bees (component `64`, non-destructively) + `honey_level` (component `63`), brushable block NBT (component `49`) and `world.devices` copied components (`pot_decorations`, `banner_patterns`, names, etc.). `run_is_block_place` reserves and unpacks component `62` for all container blocks (writing only the newly placed half's slot range on double-chest joins) and refreshes neighbor comparators.
- **World transfer & Heavy Core:** `pumpkin/src/entity/player.rs` (`teleport_world`) now uses `BlockPos::floored`, `current_world.dimension_type.name()`, `biome::hash_seed` and `new_world.sea_level`. `pumpkin-config/src/lib.rs` and `pumpkin/src/entity/mob/drops.rs` add `survival.skyblock_heavy_core_breeze_chance` (default `0.075`, scales `+0.01 * looting`, set `0.0` to disable) so Skyblock players can craft the Mace without Trial Chambers.
- **Verification & limits:** `cargo check --offline -p pumpkin -j 3`, `rustfmt --edition 2024 --config skip_children=true --check` and `git diff --check` passed. Independent `GPT-6.2-sol` (`xhigh`) review and live in-game verification remain pending. Check torches and roof overhangs across chunk seams, Creative Ctrl+Pick + placement of full chests (including next to an existing single chest), hives, decorated pots, suspicious sand, Breeze Heavy Core drops and world transfer at negative coordinates.

### Follow-up review of phases 11–13

| Severity | Changes | Pending in-game checks |
| --- | --- | --- |
| High | Fixed hive transport above three bees, failed Allay deliveries, failed zombie villager conversions and hopper access during packed container placement. | Lower the hive limit before placement. Fill the item cap before delivery and the villager cap before curing. Place a loaded box against an active hopper and compare total item counts. |
| Medium | Persisted Sniffer and Allay cooldowns. Preserved imported brushable stack counts and original item NBT. Shared the stroke interval across players. | Restart during cooldowns. Copy a brushable block containing a named stack, then brush it with two players. |
| Low | Updated outdated hive and archaeology notes. | Earlier saves cannot recover item counts or component data already discarded. |

### Phase 1 implementation and verification scope

- **Furnace, smoker and blast furnace** — First implementation added in `pumpkin/src/block/blocks/furnace.rs`. The recipe index in `pumpkin/src/net/recipes.rs` uses the bundled smelting, smoking and blasting data. Processing covers fuel and bucket remainders, blocked outputs, input changes, lit state and progress. The inventory sidecar persists timers and production counts by recipe. Experience is rounded per recipe when the player collects output or the block breaks. Player extraction, hopper routing and dropper insertion have furnace-specific rules. Gameplay verification remains open, especially reloads, concurrent viewers, bucket handling, experience rounding and automation.
- **Explosions** — TNT, creepers, large fireballs and wither skulls share entity damage and knockback in `pumpkin/src/world/explosion.rs`. The server samples cover before destroying blocks. Mob griefing controls block destruction separately. Check partial cover, difficulty scaling, projectile impacts, shields and knockback in game.
- **Block loot** — The generator in `pumpkin-data/build/block.rs` now preserves quantity functions, tool predicates, pool conditions and probability data. `pumpkin/src/block/mod.rs` evaluates alternatives, state-dependent counts, shears, Silk Touch, Fortune and explosion decay. The `mobExplosionDropDecay` and `tntExplosionDropDecay` game rules default to true and false respectively. Phase 2 shares the component reader used by both enchantments. Verify the drops in game. Dynamic decorated pot contents and generic component/state copying remain outside this pass.

### Phase 1 review findings

| Severity | Finding | Change |
| --- | --- | --- |
| High | A delayed click could transfer output after the block had already copied it for drops. | Revalidate the open menu after locking it. Drain slots and stored experience together on removal. |
| Medium | Bottom hoppers preferred bucket remainders to output. Comparator signals could remain stale after manual changes. | Prioritize output, limit empty buckets to one and refresh comparators after inventory changes. |
| Medium | Damage cooldown could suppress blast knockback. Drop decay was tied to the source alone. | Apply impulse separately and consult the two explosion drop rules. |
| Low | Aggregating fractional experience across recipes changed the payout distribution. | Track counts per recipe and share one rounding step across its tag or list of ingredients. |

Saving now snapshots timers and slots together. The existing shutdown sequence already stops gameplay before saving, so the review found no confirmed shutdown data loss.

The phase passed `cargo check --offline -p pumpkin -j 3`, Rust formatting and Git whitespace checks. No tests or server sessions were run. The remaining manifest warning concerns the existing unused `tauri-winres` dependency.

### Phase 1 follow-up to 8b0afff85

The second review identified one high and seven medium severity issues. The following changes still need in-game verification.

| Severity | Change | Check in game |
| --- | --- | --- |
| High | All explosion sources pass through one cancellable event before blast effects. | Cancel TNT, creeper, crystal, fireball and wither skull explosions. Check one event per blast and no area damage, impulse or block loss. Direct projectile hits remain separate. |
| Medium | Hopper approvals cover the actual transfer and both inventories are rechecked after callbacks. | Leave room for a bucket only. Cancel the bucket transfer or change the destination in the callback. |
| Medium | Hopper reads use loaded chunks only and both endpoints must be watched. | Unload a neighboring island and check that the hopper neither transfers nor reloads it. |
| Medium | Breaking a furnace respects tile drops and skipped drops for banked XP. | Break a hopper-drained furnace with tile drops disabled. Check manual collection separately. |
| Medium | Block breaks apply the returned loot and XP decisions independently after a successful write. | Disable ordinary loot and set a custom XP amount. Repeat with the break cancelled. |
| Medium | Wet blocks use the higher blast resistance and retain water if destroyed. | Compare dry and waterlogged stairs with a block behind them. |
| Medium | Blasts damage existing dropped stacks and push survivors. | Compare ordinary items, nether stars and newly generated blast loot. |
| Medium | Tall grass and large ferns remove matching halves together and roll loot once. | Shear either half, cancel a break and check an unrelated adjacent plant. |

### Manual verification for the server owner

1. Smelt ore, smoke food and blast ore. Swap the input mid-cycle, block the output and restart with fuel remaining. Check two viewers and the comparator. Break the furnace while another player takes the output and confirm the total item count.
2. Feed a furnace from above and from the side. Extract below, then collect the next result manually. Check stored XP with two different recipes, a lava bucket and a wet sponge.
3. Compare a TNT blast in the open and behind cover. Repeat with a creeper and mob griefing off. Check nearby mobs and the absence of duplicate player damage.
4. Break single and double slabs, immature and mature wheat, gravel, copper ore and leaves with suitable tools. Compare ordinary drops with shears, Fortune and Silk Touch.

## 1. Enchanting and repair systems

### Phase 2 implementation

The local Gemini report lists 22 missing effects and partial Frost Walker support at baseline. Phase 1 covered Silk Touch and Fortune for block drops. The following paths cover the remaining 20 effects and Frost Walker. Gameplay verification is still open.

- **Anvil and grindstone** — `pumpkin/src/entity/enchanting/repair.rs` computes both the preview and the transaction. Anvils use repair materials, combining, book compatibility, prior work penalties, level costs and degradation. Grindstones remove non-curse enchantments, refund experience and combine matching items with a 5% durability bonus. Both menus reserve the output destination before taking inputs. Closing a temporary menu returns only the inputs.
- **Treasure** — A librarian offers a book selected from the tradeable tag using its UUID. The trade consumes a book and emeralds. Fishing rolls level 30 enchantments from the random loot tag for books, bows and rods. Phase 9 expands the fishing and villager tables.
- **Tools, armor and movement** — Aqua Affinity changes mining under water. Swift Sneak, Depth Strider and Soul Speed update movement attributes. Frost Walker freezes exposed water sources and schedules thawing. Binding Curse restricts armor removal and Vanishing Curse filters death drops when inventory is lost.
- **Combat** — Smite, Bane of Arthropods and Impaling use entity tags. Knockback, Fire Aspect, Sweeping Edge, Looting and Thorns affect combat or rewards. The projectile path handles Punch, Flame, Multishot, Piercing, Riptide, Channeling and thrown Impaling.

### Phase 2 independent review

| Severity | Finding | Resolution |
| --- | --- | --- |
| High | No confirmed duplication or deadlock in the reviewed changes. | Runtime verification remains open. |
| Medium | Walking mobs received the same impulse at both Knockback levels. Fire-immune mobs could burn. | Scale the second impulse by level and check the entity type before ignition. |
| Medium | Thorns missed ranged attackers and reflected kills could lose player credit. Multishot charged one durability point. | Apply retaliation to the shooter, record successful reflected hits and roll wear for three arrows. |
| Low | Anvil wear could leave stale menus after breakage. Fast movement allowed sweeping. | Match all three anvil states on close and check horizontal travel before a sweep. |

The final source passed `cargo check --offline -p pumpkin -j 3`, Rust formatting and Git whitespace checks. The existing `tauri-winres` manifest warning remains. No tests or server sessions were run.

### Phase 2 follow-up to 94ad1e699

The source review confirmed three reported issues and found two more in combat and equipment drops. Gameplay verification remains open.

| Severity | Correction | Manual check |
| --- | --- | --- |
| High | The grindstone preserves both identical non-damageable inputs when the result can stack. Otherwise it refuses the pair. The menu checks result components and count again before payment. | Use two identical non-cursed enchanted books. Expect two plain books on normal and shift clicks. With only one free space in a book stack and no free slot, neither input should be consumed. |
| Medium | Anvil rename-only operations ignore unused compatible right inputs, including their prior work cost. Only actual repair or enchantment work increases the penalty. | Rename a fully repaired tool with a matching plain tool or spare material on the right. Compare the price with an empty right slot, including the 39-level cap. |
| Low | Fishing treasure eligibility checks four 5×5 layers around the hook at retrieval. Flowing water, obstructions and mixed layers fail the check. | Compare source water and flowing water in the same pool. Inspect eligibility before the random roll. |
| Medium | Riptide keeps the launching trident's Impaling level and shares the thrown trident's target check. Dead targets no longer consume the spin. | Compare a guardian and a zombie with and without Impaling. Switch slots before impact. |
| Medium | Mob equipment drops honor Curse of Vanishing. | Compare cursed and ordinary equipment when the wearer dies and when gear is removed manually. |

### Remaining limits

- Looting modifies the existing mob reward tables. Phase 9 adds equipment drops and cooked meat conversion. Phase 10 replaces the Bane timer with Slowness and adds light and neighbor checks to ice aging.
- Phase 10 checks Riptide along the movement segment. Channeling covers exposed impacts and rods in thunderstorms. Full weather behavior, lightning transformations and rod power belong to phase 5. The `/enchant` command remains in phase 7.

### Manual verification for the server owner

1. Combine equal-level books, try incompatible pairs and repair a damaged tool with excess material. Compare the survival cost at 39 and 40 levels. Close each menu with a preview showing, then repeat with a full inventory.
2. Grind a cursed item with another enchantment. Check the retained curse, XP and durability. Trade twice with the same librarian and compare the book, payment and uses after reopening.
3. Compare Knockback I and II, arrows against shields, Multishot pickup, Thorns against a skeleton and trident impacts in water and storms. Check frost formation and thawing, underwater mining and both death inventory rules.

---

## 2. Workstations and interactive blocks

### Phase 3 implementation

| Feature | Implemented behavior | Main source under `pumpkin/src/` |
| --- | --- | --- |
| Stonecutter | The server sends bundled cuts in the same order it uses for button selection. Output requires a matching input and enough destination space. | `net/cutting.rs`, `net/menus.rs` |
| Loom | Banner and dye slots, optional pattern items, registry-backed pattern selection, up to six layers and reusable pattern items. | `net/cutting.rs`, `net/packet/config.rs` |
| Lectern | Writable and signed books, shared page changes, reader windows, book removal, comparator strength and a short redstone pulse. Adventure players can read. | `block/interactive.rs`, `block/structures.rs` |
| Sponge | Bounded flood fill drains water and waterlogged blocks within six steps, up to 65 cells. Wet sponges dry in the Nether. Furnace drying uses bundled recipes. | `block/structures.rs` |
| Pointed dripstone | Direction, thickness, support updates, falling stalactite damage, growth and water or lava collection in cauldrons. | `block/structures.rs`, `entity/falling_block.rs` |
| Beehive and bee nest | Nearby flower detection, nectar return, three occupants by default (configurable from 1 to 16), honey production, harvesting with bottles or shears, smoke and anger. Stored bees retain UUID, age and health. | `block/interactive.rs`, `entity/mob/mod.rs` |
| Copper | Four stages, nearby copper age checks, waxing, axe scraping, state transfer and cleaning by channeling lightning. | `block/structures.rs`, `entity/shots.rs` |
| Campfire | Four food slots, recipe timers, cooling, cooked drops, splash water extinguishing and food display updates. | `block/interactive.rs`, `net/world_admin.rs`, `entity/potions.rs` |
| Conduit | Water and frame checks, effects for wet players, mining and breathing support, and damage to eligible submerged hostiles at full strength. | `block/interactive.rs`, `entity/survival.rs`, `entity/player.rs` |
| Scaffolding | Support distance, bottom state, collapse and fall-distance reset. The client controls climbing and sneaking. | `block/structures.rs`, `entity/survival.rs` |
| Decorated pot | Single-stack insertion, empty-hand withdrawal, wobble, comparator output and projectile breakage. | `block/interactive.rs`, `entity/shots.rs` |
| Lodestone | Compass binding stores the dimension and packed block position. | `block/interactive.rs`, `pumpkin-protocol/src/codec/slot.rs` |
| Painting | Largest fitting placeable variant, wall and space checks, facing, metadata, size-dependent hitbox, persistence and removal on support loss. | `entity/animals.rs`, `entity/persistence.rs` |

### Phase 3 independent review

| Severity | Finding and disposition |
| --- | --- |
| High | Separate writes can restore an older inventory or block after an interruption. The server now checkpoints `pumpkin-interactive-v1.json` at periodic player saves and player disconnects as well as shutdown. This reduces the window. Atomic recovery across chunks, players and the sidecar remains open. |
| Medium | Lectern viewers could disagree about the page or retain an old book. Serialize reader changes, update every reader and close all views on removal. Workstations now support stacking compatible outputs and shift-clicking complete batches. |
| Medium | Campfire items were absent from client updates. Send visible items on insertion, cooking and chunk load. Painting bounds now use variant dimensions on placement and reload. |
| Medium | Stored bees retain identity, age and health. Silk Touch carries occupant NBT in the bees component. Placement assigns fresh UUIDs. The configured limit applies to new entries, while transport preserves up to 16 occupants. |
| Low | Adventure players can open and page through a lectern while book insertion and removal remain restricted. |

The development check `cargo check --offline -p pumpkin -j 3`, Rust formatting and Git whitespace checks passed. Cargo reported the existing unused `tauri-winres` dependency warning. No automated tests or gameplay sessions were run.

### Phase 3 follow-up to 8b3ec530a

| Severity | Correction | Manual check |
| --- | --- | --- |
| Medium | Normal hive exits use the facing side. A blocked or unloaded exit keeps the occupant and delays honey production. Removing the hive uses its vacated space or a free neighbor. | Cover the roof, block the front, wait for a ready bee and reopen the front. Verify one release per occupant. |
| Medium | Conduit frames, players and targets share a water check covering bubble columns, aquatic plants and waterlogged blocks. Dead targets no longer consume the attack. | Replace an inner water cell with a bubble column, then air. Compare the player effect and full-frame targeting. |
| Low | Stonecutter and loom quick moves fill compatible stacks and preserve the excess in the source slot. | Shift-click 40 stone into 32. Expect 64 in the cutter and 8 in the original slot. Repeat with matching and different banner components. |
| Medium | Waterlogged dripstone tips no longer copy water into air during growth or fill cauldrons. The support search rejects oppositely facing segments. | Compare a submerged tip and a dry tip with the same water supply. Check both growth directions and the cauldron below. |

### Remaining limits and manual verification

The sidecar stores fork-specific device data. Keep it with the matching world and player backup. Phase 8 covers Java inventory migration. Bee flight and weather behavior still differ from vanilla.

1. Compare stonecutter outputs with the selected recipe. Try a full inventory, a partial stack, repeated shift-clicks and closing with a preview. Apply six banner layers and confirm the special template survives.
2. Open one lectern from two clients. Turn pages, monitor a comparator and take the book once. Break the block while a reader is connected.
3. Cook four foods, extinguish, relight and reload. Check visible food and total drops. Fill and empty a pot, then break it with a projectile. Restart with stored items and compare totals.
4. Check a smoked and unsmoked hive, partially and fully built conduits, copper door halves, a bound compass, sponge range, dripstone growth, scaffold overhangs and large paintings at wall edges.

---

## 3. Trial Chambers and item mechanics

### Trial Chambers (phase 6, skipped)

The Skyblock project skips this phase. The table records the deferred features for reference. No trial encounters or alternative Heavy Core source were added in phase 7.

| Feature | Missing 1.21.4 Vanilla Behavior | Target Code Location |
| :--- | :--- | :--- |
| **Trial Spawner** (`trial_spawner`) | Player-count-scaled wave spawning, normal vs. Ominous mode (triggered by Bad Omen -> Trial Omen), 30-minute cooldown state, and ejecting loot (including Trial Keys / Ominous Trial Keys). | `pumpkin/src/block/spawner.rs` |
| **Vault & Ominous Vault** (`vault`) | Per-player unlock tracking (each player can unlock a vault once), consuming `trial_key` or `ominous_trial_key`, cycling display items, and ejecting 1.21 loot tables (including Heavy Core). | `pumpkin/src/block/blocks/` |

### Phase 4 implementation

| Area | Server behavior | Main source under `pumpkin/src/` |
| --- | --- | --- |
| Shield | Blocking takes five ticks to activate. Melee hits, sweeping attacks, axes, Riptide, bees, projectiles, shulker bullets and explosions use the attack direction. Piercing arrows bypass the shield. | `entity/survival.rs`, `entity/player.rs`, `entity/shots.rs`, `world/explosion.rs` |
| Arrows | Bows and crossbows select normal, spectral or tipped ammunition. Charged crossbows and recovered arrows retain components. Infinity only saves ordinary bow ammunition. Timed tipped effects use one eighth of their duration. | `entity/shots.rs`, `entity/potions.rs` |
| Dispensers | Launch arrows, eggs, snowballs, wind and fire charges, splash and lingering potions, experience bottles and fireworks along the facing direction. Droppers retain ordinary item transfer and ejection. | `block/blocks/redstone/dispenser.rs`, `entity/shots.rs`, `entity/use_item.rs` |
| Wolf armor | The owner can equip a tamed adult wolf, repair damaged armor on a sitting wolf with armadillo scutes, or remove armor with shears. Damage uses the wolf armor bypass tag. Equipment and wear persist with the wolf. | `entity/animals.rs`, `entity/mob/mod.rs`, `entity/persistence.rs` |
| Brush | Ten strokes over 100 ticks update dust and show the reward. Completion replaces suspicious sand or gravel, drops the stored stack and wears the brush. Aim, reach, tool and block state are checked during use. | `entity/use_item.rs` |
| Ominous bottle | Grants Bad Omen I–V for 120,000 ticks. Milk clears it. Village raids are excluded and Trial Omen belongs to skipped phase 6. | `entity/potions.rs`, `entity/mob/villager.rs` |
| Goat horn and spyglass | Horn range and cooldown come from the instrument definition. The spyglass broadcasts the hand pose and start and stop sounds. | `entity/use_item.rs`, `net/packet/config.rs` |
| Chorus fruit | Up to 16 attempts to find clear space on solid ground inside the border in loaded chunks. Includes teleport sounds and a 20-tick cooldown. | `entity/use_item.rs` |

### Phase 4 follow-up to 91a966f20

| Severity | Correction | Manual check |
| --- | --- | --- |
| Medium | Timeouts and world exits bypass impact effects and pickup drops. A Loyalty trident can still return to its online owner in the world. | Compare a short-lived arrow in flight with a block hit. Check a Loyalty trident and a pearl leaving the world. |
| Medium | A crossbow can load a held rocket. Directed rockets check intermediate positions for walls. Bows still use arrows. | Hold a rocket opposite a crossbow, charge, reconnect and fire at a thin wall. Compare one rocket with Multishot. |
| Medium | The common impact path applies 3 base damage for snowballs hitting Blazes. | Compare a player and dispenser hitting a Blaze, then repeat with an egg and a different mob. |
| Medium | Firing validates the complete charged list before clearing it. Each shot uses its stored item and components. Wear is one point per arrow or three per rocket before Unbreaking. | Charge three arrows, modify the enchantment on the charged weapon and check that the stored count survives. An invalid payload must leave the charge intact. |
| Low | Dead mobs and players no longer intercept projectiles during the death animation. | Fire through a dying mob at a living target and repeat with Piercing. |

### Phase 4 limits and deferred verification

- Archaeology supports six weighted loot tables, optional loot seeds, biome fallback and imported brushable item NBT. Players share one stroke per block every ten ticks. After 40 idle ticks, progress drops by two and continues decaying every four ticks.
- Phase 10 adds inline horn instruments, star-dependent firework damage and dispenser spread. Gameplay comparisons are pending.
- The development check `cargo check --offline -p pumpkin -j 3` passed with the existing unused `tauri-winres` dependency warning.
- The follow-up used source review only. In-game verification remains with the server owner.

For gameplay verification, check shields from the front and rear immediately after raising and after five ticks. Repeat with Piercing, a shulker bullet and an axe. Compare bow and crossbow ammunition counts with Infinity and Multishot. Fire each dispenser projectile horizontally and vertically and compare a dropper. Reload a damaged wolf, interrupt brushing and finish with two players targeting the same block. Check that milk clears Bad Omen and approaching villagers does not start a raid, horn cooldown, spyglass cancellation and chorus fruit near the world border.

---

## 4. Weather, Status Effect Triggers & Special Mob Mechanics

### Phase 5 implementation

- **Lightning** — During Overworld thunderstorms, watched chunks can receive strikes. `world/storm.rs` looks for exposed rods within 128 blocks in loaded chunks. Rods emit strength 15 for eight ticks. Natural strikes and Channeling share impact damage, ignition, copper cleaning, creeper charging, mooshroom color changes and conversion of pigs and villagers into zombified piglins and witches.
- **Status effects** — `entity/special.rs` handles Infested after damage (10% chance of one or two silverfish). Death consumes Wind Charged, Weaving and Oozing once. They apply radial knockback, attempt to place two or three supported cobwebs and spawn two medium slimes respectively. Weaving reduces the cobweb speed penalty for walking mobs. Player movement relies on client behavior.
- **Guardians** — Visible survival and adventure players can be targeted by an 80-tick beam (60 for elders). Elder guardians periodically apply Mining Fatigue III within 50 blocks.
- **End crystals and charged creepers** — Crystals placed on obsidian or bedrock heal a nearby dragon and explode on hit. Charged creepers have a larger explosion and can drop at most one eligible victim head per blast when mob loot is enabled.
- **Allays, piglins and sniffers** — Give an Allay a sample to collect matching drops and deliver them directly to the owner. An amethyst shard near a playing jukebox duplicates an eligible Allay. Piglins collect one dropped gold ingot and barter after 120 ticks. Adult sniffers dig on suitable ground for torchflower seeds or pitcher pods.

### Phase 5 follow-up to 03a4890c6

| Severity | Correction | Manual verification |
| --- | --- | --- |
| Medium | Wind Charged impulses decay independently of navigation. Non-walking mobs use the loaded collision solver and update their position, bounds and tracking together. Players keep packet-driven positions. | Disable flying and aquatic AI. Trigger Wind Charged near a flying mob, a fish and a player. Check a low ceiling, chunk crossing and residual velocity. |
| Medium | A world reserves each crystal base during placement. A competing player cannot consume a crystal there. The placement checks space again after taking payment and refunds a failed survival placement. | Place from two clients at the same time on one obsidian block. Confirm one crystal and one item spent. Repeat with a chunk limit blocking insertion. |
| Medium | Crystal occupancy now covers the entire two-block column above the base. The old box had zero width and depth. | Put an entity near the middle of the upper cell, then outside the column. Only the occupied column should prevent placement. |
| Medium | Lightning uses the block opposite the rod's facing as the initial copper target. A non-copper support prevents a fallback to unrelated copper beneath the rod. | Compare wall, floor and ceiling mounts. Check natural strikes and Channeling where the rod is exposed. |
| Low | Sniffer digging and reward checks use the same bundled `minecraft:sniffer_diggable_block` tag. | Check pale moss and muddy mangrove roots. Replace the ground with stone during a dig and confirm no reward. |

The rod search skips chunks and sections entirely outside the 128-block sphere. This reduces the search space. Runtime impact has not been measured.

### Phase 5 limits and verification

- Strike selection does not check biome precipitation. Conversions create replacement mobs without transferring every original property. Check rod attraction near chunk boundaries, redstone reset, copper, fire and conversions.
- Guardian damage, dig timing and item delivery are approximations. Verify interrupted beams, multiple crystals, mob movement, cooldowns and save/reload during bartering. Allays deliver directly instead of throwing items.
- Check competing player, hopper and mob pickups, lethal damage with a totem, simultaneous effects and charged explosions with multiple victims. Source review is complete for the findings above. Gameplay checks remain pending.

---

## 5. Administration commands (phase 7)

| Command | OP level | Behavior |
| --- | --- | --- |
| `/enchant <targets> <enchantment> [level]` | 2 | Apply a compatible enchantment to selected online players' main-hand items. The default level is 1. Reject invalid levels, duplicate enchantments and conflicts. Accept names with or without the `minecraft:` prefix. |
| `/spawnpoint [targets] [x y z] [angle]` | 2 | Default to the sender and their position. Persist forced coordinates and yaw in player NBT. A later bed interaction replaces the forced spawn. Blocked personal spawn points fall back to world spawn. |
| `/setworldspawn [x y z] [angle]` | 2 | Update the main world's spawn, notify connected clients and persist it with level data on shutdown. Select an open, supported location on the island. The command does not create a platform. |
| `/whitelist on\|off\|list\|reload\|add <entry>\|remove <entry>` | 3 | Manage names and UUIDs in the whitelist section of `config/features.toml`. Changes affect subsequent logins. Reload only refreshes the whitelist. It requires an explicit boolean `whitelist.enabled`. A missing section, missing flag or invalid configuration leaves the live policy unchanged. Existing sessions stay connected. |

Both spawn commands accept relative block coordinates and relative yaw from players. Console callers must provide absolute coordinates and explicit targets for personal spawns. The project supports a single gameplay world.

### Phase 7 follow-up to 5bb5c88f3

| Severity | Correction | Manual verification |
| --- | --- | --- |
| Medium | Signed and unsigned player commands run preprocessing and send events once each unless cancelled earlier. Console and RCON use `ServerCommandEvent` with a `Console` or `Rcon` source. Public `handle_command` follows the same rules. Permission checks use the original sender and final text. | Cancel and rewrite commands from each source. Confirm a rewrite cannot grant a console-only permission. |
| Medium | RCON awaits command completion before sending output. Empty results still receive a response with the request ID. | Run a command with delayed output and a cancelled command on one connection. |
| Medium | RCON buffers partial frames, consumes all complete requests in order, validates frame boundaries and writes complete replies. | Split a request between writes and send two requests together. Check response IDs and order. |
| Medium | A configured RCON connection limit now counts live sessions. Zero remains unlimited. | With a limit of one, keep one client open, try another and reconnect after closing the first. |
| Medium | Actual landings require a supported floor, two air blocks and a location inside the world border. An unusable personal point falls back to the world spawn. | Remove the floor, block headroom or place a fence. Verify that the saved spawn and compass anchor remain unchanged. |

No separate lobby is configured. When the world spawn is unsafe, the server searches up to four blocks along each axis. If no candidate fits, it declines the first login or stops the respawn or default world transfer. Restore the platform or set a safe spawn from the console. Existing saved logout positions are unaffected.

Plugin authors constructing `ServerCommandEvent` directly must provide `source`. The existing constructor defaults to the local console. Rebuild native plugins against the updated event definition.

Pending verification covers item synchronization, mixed targets, bed replacement, blocked personal spawns, compass updates, restart persistence, whitelist reload after invalid edits, and plugin cancellation before side effects.

---

## 6. Existing implementations and known gaps

- **Shulker** — Homing bullets, 200 ticks of Levitation, closed-shell armor and arrow immunity exist in `entity/shulker.rs` and `entity/mob/mod.rs` under `pumpkin/src/`.
- **Dispenser** — Phase 4 covers projectile launch. See the remaining verification points above.
- **Shield** — Phase 4 checks the incoming direction and the activation delay.

The following systems have existing code paths. Individual mechanics may still need work.
- **Redstone & Automation:** Wire, Repeater, Comparator, Piston & Sticky Piston (Slime/Honey BFS + Quasi-Connectivity), Observer, Dispenser (partial), Dropper, Crafter, Hopper, Daylight Detector, Sculk Sensor & Calibrated Sculk Sensor, Copper Bulb, Note Block, Tripwire Hook/String, Target Block, Buttons, Levers, Pressure Plates, Doors/Trapdoors/Fence Gates, TNT (see phase 1).
- **Workstations & Storage:** Crafting Table, Furnace/Smoker/Blast Furnace (see phase 1), Brewing Stand (including Splash & Lingering Potions + Area Effect Clouds), Enchanting Table, Smithing Table (Netherite + Armor Trims), Cartography Table, Beacon (persistent pyramid + AoE), Jukebox, Shulker Box, Ender Chest, Chest/Barrel, Bundle, Signs, Cauldron, Beds/Sleeping.
- **Survival & Combat:** Item durability, Unbreaking, Mending, armor defense/toughness/EPF, Directional shield blocking + Axe 5s shield disable, Totem of Undying, Mace Smash (`density`/`breach`/`wind_burst`), Wind Charge, Ender Pearl, Snowball, Bow/Crossbow/Trident, Elytra + Firework Rocket boosting, Fishing, Hunger/Food, Drowning/Freezing/Fire/Lava/Cactus/Suffocation/Void hazards.
- **Entities, Transport & Mobs:** Boats/Rafts, Minecarts (Standard/Chest/Hopper/Furnace), Horse/Donkey riding + inventory, Armor Stand, Item Frame / Glow Item Frame, Leads, Shearing, Animal feeding/breeding, Villager professions/5-level trades/restock/breeding/Zombie Villager curing, Iron Golem spawning/defense, 3D A* pathfinding, Bosses (Ender Dragon, Wither, Warden).
- **World Physics:** Natural crop/stem/sapling/cactus/bamboo/kelp/sugar cane/sweet berry/cocoa growth, Bone Meal fertilizing, Water/Lava flow & bucket waterlogging, Fire spread (`doFireTick`), Falling blocks (Sand/Gravel/Anvil).
