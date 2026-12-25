# Missing Vanilla Gameplay Features (Minecraft 1.21.4)

This working backlog covers missing and partial Minecraft Java Edition **1.21.4** (protocol 769) features. The source review at `62bb9b5aa` provides the baseline. Gameplay verification is separate. The following areas are excluded.
- Nether & End dimensions / portals
- World & structure generation
- Advancements *(explicitly out of scope)*
- Phantom mobs and insomnia spawning. The protocol registry and phantom membrane brewing ingredient remain available.
- Village raids, Raid Omen triggers, waves, raid boss bars and victory rewards. Bad Omen remains an ordinary status effect. Villager trading, restocking, curing and natural iron golem spawning remain in scope.
- Commands explicitly excluded or removed (`/execute`, `/clone`, `/data`, `/locate`, `/restart`, `/pumpkin`, `/transfer`, `/me`, `/msg`, `/worldborder`, `/item`, `/loot`, `/recipe`, `/spreadplayers`, `/tag`, `/trigger`, `/attribute`, `/ride`, `/tick`, `/random`)

The separate local report `missing-enchantments-1.21.4.md` describes the original enchanting and repair backlog.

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

1. Read `region/r.*.*.mca` and preserve the original region bytes in `pumpkin-vanilla-1.21.4/` inside the world. A retry refuses a changed source if the archive already contains a different copy.
2. Match each inventory to its chunk coordinates, block state and slot layout. Existing `pumpkin-furnaces-v1.json` entries win, including both positions of a double chest. Pair matching chest halves across chunk boundaries. Import barrels, shulker boxes, hoppers, furnace variants, brewing stands, dispensers, droppers and crafters.
3. Preserve slot indices, counts and supported protocol 769 patches. Conversion covers damage, unbreakable flags, normal and stored enchantments, names, lore, model data, potions, stew, books, trims, banners, fireworks, registry instruments, maps, lodestones, nested inventories, component removals and other payloads in `pumpkin/src/server/vanilla_components.rs`. Namespaced enchantments resolve against the short registry keys. Unsupported items, duplicate slots or unsupported components skip the entire affected inventory. The archive preserves the original data. Locked and unresolved loot containers are excluded. Furnace recipe names resolve to the active recipe counter keys. Remaining burn time is preserved. Without an explicit original duration, the display duration is estimated from the current fuel slot and is never shorter than the remaining burn time.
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
- Skyblock omits explorer maps with no destination and uses oak for boat purchases. Personal reputation discounts and biome-specific variants are outside this implementation.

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

- Frosted ice advances through ages 0–3. Scheduled ticks consider adjacent ice, daylight through the column and nearby light sources. This local calculation does not simulate all weather or indirect skylight. Bane applies Slowness IV to eligible targets using the active effect map.
- Riptide adds launch momentum, checks overhead clearance and tracks the first living target along the movement segment for up to 20 ticks. The spin ends on collision and rejects long position jumps. Ground lift uses velocity and depends on client movement updates.
- Firework stars control blast strength. Rockets without stars do no blast damage. Damage falls with distance within five blocks and checks cover, player eligibility and PvP. An attached rider takes the direct hit. Rockets do not destroy blocks.
- Dispensers use different spread for ordinary shots, bottles and fire charges. Added player and armor stand equipment, tame horse equipment, sheep and hive shearing, bottle filling, mud, powder snow, aquatic buckets, spawn eggs, armor stands, shulker boxes, boats and minecarts. Flint and steel can relight dry campfires and candles. Failed bone meal attempts keep the item. Droppers bypass these actions.
- Inline instruments support a sound reference or an embedded sound event, duration, range and an NBT description. Runtime limits are 72,000 ticks and 4,096 blocks. The component layout follows the [1.21.4 protocol schema](https://github.com/PrismarineJS/minecraft-data/blob/master/data/pc/1.21.4/protocol.json).
- A dispenser can supply the final carved pumpkin or Wither skeleton skull for a snow golem, iron golem or Wither. The server checks the shape and difficulty before consuming blocks. Each removal compares the original state. If a concurrent edit prevents completion, the server attempts to restore removed blocks.
- Limits include equipment for arbitrary hostile mobs and custom entity data in spawn eggs and buckets. Unsupported entity payloads and decorated boxes are ejected intact. Phantom remains excluded.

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
