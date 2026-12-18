# Missing Vanilla Gameplay Features (Minecraft 1.21.4)

This working backlog covers missing and partial Minecraft Java Edition **1.21.4** (protocol 769) features. The source review at `62bb9b5aa` provides the baseline. Gameplay verification is separate. The following areas are excluded.
- Nether & End dimensions / portals
- World & structure generation
- Advancements *(explicitly out of scope)*
- Commands explicitly excluded or removed (`/execute`, `/clone`, `/data`, `/locate`, `/restart`, `/pumpkin`, `/transfer`, `/me`, `/msg`, `/worldborder`)

The separate local report `missing-enchantments-1.21.4.md` describes the original enchanting and repair backlog.

---

## Delivery plan

Phase numbers below indicate implementation order. The numbered sections that follow group features by topic.

| Phase | Scope | Status |
| --- | --- | --- |
| 1 | Furnace family, explosion damage and block loot | Implemented, gameplay verification pending |
| 2 | Enchantment effects, anvil, grindstone and enchanted loot | Initial implementation, gameplay verification pending |
| 3 | Workstations and interactive blocks including lecterns and campfires | Pending |
| 4 | Items, directional shields, dispenser projectiles and combat | Pending |
| 5 | Mob behavior, weather, lightning and potion triggers | Pending |
| 6 | Trial Chambers mechanics | Pending |
| 7 | 14 missing commands listed below | Pending |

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

### Manual verification for the server owner

1. Smelt ore, smoke food and blast ore. Swap the input mid-cycle, block the output and restart with fuel remaining. Check two viewers and the comparator. Break the furnace while another player takes the output and confirm the total item count.
2. Feed a furnace from above and from the side. Extract below, then collect the next result manually. Check stored XP with two different recipes, a lava bucket and a wet sponge.
3. Compare a TNT blast in the open and behind cover. Repeat with a creeper and mob griefing off. Check nearby mobs and the absence of duplicate player damage.
4. Break single and double slabs, immature and mature wheat, gravel, copper ore and leaves with suitable tools. Compare ordinary drops with shears, Fortune and Silk Touch.

## 1. Enchanting and repair systems

### Phase 2 implementation

The local Gemini report lists 22 missing effects and partial Frost Walker support at baseline. Phase 1 covered Silk Touch and Fortune for block drops. The following paths cover the remaining 20 effects and Frost Walker. Gameplay verification is still open.

- **Anvil and grindstone** — `pumpkin/src/entity/enchanting/repair.rs` computes both the preview and the transaction. Anvils use repair materials, combining, book compatibility, prior work penalties, level costs and degradation. Grindstones remove non-curse enchantments, refund experience and combine matching items with a 5% durability bonus. Both menus reserve the output destination before taking inputs. Closing a temporary menu returns only the inputs.
- **Treasure** — A librarian offers a book selected from the tradeable tag using its UUID. The trade consumes a book and emeralds. Fishing rolls level 30 enchantments from the random loot tag for books, bows and rods. This uses the existing simplified fishing and villager tables.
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

### Remaining limits

- Looting modifies the existing mob reward tables. Equipment drop tables and cooked meat conversion still need separate coverage. Bane slows navigation directly. Frosted ice uses a timed thaw without the light and neighbor aging model.
- Riptide uses a timed collision check. Channeling covers exposed impacts and rods in thunderstorms. Full weather behavior, lightning transformations and rod power belong to phase 5. The `/enchant` command remains in phase 7.

### Manual verification for the server owner

1. Combine equal-level books, try incompatible pairs and repair a damaged tool with excess material. Compare the survival cost at 39 and 40 levels. Close each menu with a preview showing, then repeat with a full inventory.
2. Grind a cursed item with another enchantment. Check the retained curse, XP and durability. Trade twice with the same librarian and compare the book, payment and uses after reopening.
3. Compare Knockback I and II, arrows against shields, Multishot pickup, Thorns against a skeleton and trident impacts in water and storms. Check frost formation and thawing, underwater mining and both death inventory rules.

---

## 2. Missing Workstations & Block Mechanics

### Workstations
| Block / Feature | Missing 1.21.4 Vanilla Behavior | Target Code Location |
| :--- | :--- | :--- |
| **Stonecutter** (`stonecutter`) | Opening `WindowType::Stonecutter`, listing valid stonecutting recipes for the input block, selecting recipe index (`PLAY_CONTAINER_BUTTON_CLICK`), and crafting output. Currently only recognized as a Mason workstation. | `pumpkin/src/block/blocks/chest.rs`, `pumpkin/src/net/menus.rs` |
| **Loom** (`loom`) | Opening `WindowType::Loom`, applying banner patterns + dyes (+ pattern items like Creeper, Skull, Flow, Guster) into `minecraft:banner_patterns` component data. Currently only recognized as a Shepherd workstation. | `pumpkin/src/block/blocks/chest.rs`, `pumpkin/src/net/menus.rs` |

### World & Interactive Blocks
| Block / Feature | Missing 1.21.4 Vanilla Behavior | Target Code Location |
| :--- | :--- | :--- |
| **Sponge & Wet Sponge** (`sponge`, `wet_sponge`) | BFS absorption of up to 65 water source/flowing blocks within Manhattan distance 6 upon placement or water contact, converting `sponge` -> `wet_sponge` (and instant drying in warm/dry conditions or furnace smelting). | `pumpkin/src/block/blocks/fluids.rs` or new `sponge.rs` |
| **Pointed Dripstone** (`pointed_dripstone`) | Stalactite/stalagmite tip thickness chaining, falling stalactite damage (`2 * fall_distance` capped at 40 HP), dripping water/lava from source blocks above into cauldrons below, and slow stalactite growth. | `pumpkin/src/block/blocks/` |
| **Beehive & Bee Nest** (`beehive`, `bee_nest`) | Persistent bee occupant storage (up to 3 bees), honey level (`0..=5`) increment when bees return with nectar, shears -> 3 honeycombs, glass bottle -> honey bottle, campfire smoke calming, and bee anger when harvested without smoke. | `pumpkin/src/block/blocks/`, `pumpkin/src/entity/animals.rs` |
| **Copper Oxidation & Waxing** (`*_copper*`, `honeycomb`) | Random-tick oxidation progression across all 4 stages (Unaffected -> Exposed -> Weathered -> Oxidized) with neighborhood bias, right-click `honeycomb` waxing (all copper block/bulb/grate/door/trapdoor variants), axe right-click wax removal & oxidation scraping, and lightning de-oxidation. | `pumpkin/src/block/blocks/`, `pumpkin/src/world/mod.rs` |
| **Campfire Cooking** (`campfire`, `soul_campfire`) | Up to 4 raw food items placed on the campfire, 600-tick (30s) cooking timer, popping cooked items out on completion, and splash water bottle extinguishing. Placement, damage, shovel and water extinguishing already exist. | `pumpkin/src/block/blocks/` |
| **Conduit** (`conduit`) | Detecting valid prismarine/sea lantern 5x5 frame rings (16–42 blocks) while submerged, activating Conduit Power (Water Breathing + Night Vision + Haste) within 32–96 blocks, and attacking nearby hostile mobs at full power (42 blocks). | `pumpkin/src/block/blocks/` or `pumpkin/src/world/` |
| **Scaffolding** (`scaffolding`) | Distance property (`0..=7`) from support column, horizontal overhang collapse into falling blocks when `distance == 7`, sneak-descent, and climb-up physics. | `pumpkin/src/block/blocks/`, `pumpkin/src/block/blocks/falling.rs` |
| **Decorated Pot** (`decorated_pot`) | Single-stack item insertion/extraction (up to 64 items), wobble animation, comparator signal output, and breaking with projectiles to spill stored items. | `pumpkin/src/block/blocks/chest.rs`, `pumpkin/src/block/storage.rs` |
| **Lodestone** (`lodestone`) | Right-clicking with a compass to bind `minecraft:lodestone_tracker` component to the lodestone's dimension and block coordinates. | `pumpkin/src/block/fixtures.rs` |
| **Painting** (`painting`) | Placement on vertical walls, validating space for 1.21.4 painting variants (`assets/synced_registries.json`), spawning `EntityType::PAINTING` with motive/facing metadata, and breaking into an item drop. | `pumpkin/src/entity/animals.rs` or new `painting.rs` |

---

## 3. Missing 1.21 Trial Chambers & Item Mechanics

| Feature | Missing 1.21.4 Vanilla Behavior | Target Code Location |
| :--- | :--- | :--- |
| **Trial Spawner** (`trial_spawner`) | Player-count-scaled wave spawning, normal vs. Ominous mode (triggered by Bad Omen -> Trial Omen), 30-minute cooldown state, and ejecting loot (including Trial Keys / Ominous Trial Keys). | `pumpkin/src/block/spawner.rs` |
| **Vault & Ominous Vault** (`vault`) | Per-player unlock tracking (each player can unlock a vault once), consuming `trial_key` or `ominous_trial_key`, cycling display items, and ejecting 1.21 loot tables (including Heavy Core). | `pumpkin/src/block/blocks/` |
| **Ominous Bottle** (`ominous_bottle`) | Drinkable item granting Bad Omen I–V (`100 minutes`), which converts to Raid Omen near villages or Trial Omen near Trial Spawners. | `pumpkin/src/entity/use_item.rs`, `pumpkin/src/entity/potions.rs` |
| **Archaeology & Brush** (`brush`, `suspicious_sand`, `suspicious_gravel`) | Holding right-click to brush suspicious blocks through 4 dust stages, revealing and popping out embedded loot (pottery sherds, sniffer eggs, armor trims), and consuming brush durability. | `pumpkin/src/entity/use_item.rs` |
| **Tipped Arrows** (`tipped_arrow`) | Carrying `minecraft:potion_contents` component on fired arrow entities and applying 1/8th-duration potion effects on hit. | `pumpkin/src/entity/shots.rs`, `pumpkin/src/entity/potions.rs` |
| **Lectern** | Book placement, reading, page changes, removal and redstone output. Book editing, signing and ordinary reading already exist. | `pumpkin/src/net/menus.rs`, `pumpkin/src/entity/player.rs`, `pumpkin/src/net/packet/play.rs` |
| **Wolf Armor** (`wolf_armor`, `armadillo_scute`) | Equipping wolf armor on tamed wolves, absorbing incoming damage with crack stages, repairing with armadillo scutes, and removing with shears. | `pumpkin/src/entity/animals.rs` |
| **Goat Horn** (`goat_horn`) | Playing the horn's `minecraft:instrument` sound across a 256-block range with a 140-tick (7s) cooldown. | `pumpkin/src/entity/use_item.rs` |
| **Spyglass** (`spyglass`) | Use-item pose/sound broadcast (`ItemSpyglassUse` / `ItemSpyglassStopUsing`) while holding right-click. | `pumpkin/src/entity/use_item.rs` |
| **Chorus Fruit Teleportation** (`chorus_fruit`) | Random safe teleportation within an 8-block radius (up to 16 attempts) with a 20-tick cooldown and teleport sound upon eating. *(Currently only restores hunger/saturation.)* | `pumpkin/src/entity/use_item.rs` |

---

## 4. Weather, Status Effect Triggers & Special Mob Mechanics

### Weather & Lightning
- **Lightning Bolt (`EntityType::LIGHTNING_BOLT`):**
  - Natural lightning strikes during thunderstorms (`world/weather.rs` / `world/mod.rs`).
  - **Lightning Rod (`lightning_rod`)** attraction within 128 blocks, emitting a 15-strength redstone pulse for 8 ticks.
  - Fire ignition on impact, 5 HP lightning damage, and entity conversions:
    - `creeper` -> Charged Creeper
    - `villager` -> `witch`
    - `pig` -> `zombified_piglin`
    - `mooshroom` -> Red/Brown variant swap
  - Copper block de-oxidation around strike point.

### 1.21 Status Effect Death/Hit Triggers (`pumpkin/src/entity/potions.rs`, `pumpkin/src/entity/mob/mod.rs`)
The four 1.21 status effects can already be brewed and applied, but their triggered gameplay effects are not yet wired:
- **`WindCharged`:** Emit a wind burst explosion on entity death.
- **`Weaving`:** Place 2–3 `cobweb` blocks on entity death and allow faster movement through cobwebs.
- **`Oozing`:** Spawn 2 medium `slime` entities on entity death.
- **`Infested`:** 10% chance when taking damage to spawn 1–2 `silverfish`.

### Special Mob Behaviors (`pumpkin/src/entity/mob/`, `pumpkin/src/entity/ai/`)
- **Phantom:** Insomnia timer (`time_since_rest >= 72000` ticks = 3 in-game days) spawning phantoms at night above players under open sky.
- **Guardian & Elder Guardian:** Tracking laser beam attack and Elder Guardian's periodic Mining Fatigue III AoE pulse.

- **End Crystal:** Spawning `EntityType::END_CRYSTAL` on obsidian/bedrock, beam healing for Ender Dragon, and high-power explosion on hit.
- **Allay:** Following players holding a matching item, collecting nearby dropped items of that type, and duplicating via Amethyst Shard near a playing Jukebox.
- **Sniffer:** Sniffing and digging up `torchflower_seeds` / `pitcher_pod` from dirt/grass/moss blocks.
- **Piglin Bartering:** Picking up dropped `gold_ingot` and tossing back bartering loot after 120 ticks.
- **Creeper:** Charged Creeper boosted explosion radius + mob head drops when killing skeletons/zombies/creepers.

---

## 5. Missing Vanilla Commands
*(Excluding `/execute`, `/clone`, `/data`, `/locate`, and explicitly removed commands.)*

| Command          | Vanilla Purpose                                                                     |
| :--------------- | :---------------------------------------------------------------------------------- |
| `/enchant`       | Apply an enchantment directly to a target's held item.                              |
| `/spawnpoint`    | Set individual player respawn coordinates and angle.                                |
| `/setworldspawn` | Set the global world spawn point and angle.                                         |
| `/whitelist`     | Manage server allowlist (`on`, `off`, `list`, `add`, `remove`, `reload`).           |
| `/item`          | Modify or copy items in entity or block inventory slots (`replace`, `modify`).      |
| `/loot`          | Drop, give, insert, or spawn items from loot tables.                                |
| `/recipe`        | Grant or revoke recipe book entries (`give`, `take`).                               |
| `/spreadplayers` | Randomly teleport entities across an area with minimum spacing.                     |
| `/tag`           | Add, remove, or list entity scoreboard tags.                                        |
| `/trigger`       | Allow non-OP players to trigger `trigger`-type scoreboard objectives.               |
| `/attribute`     | Query or modify entity attributes and modifiers (`base`, `modifier`).               |
| `/ride`          | Mount or dismount entities programmatically.                                        |
| `/tick`          | Control server tick rate (`query`, `rate`, `freeze`, `unfreeze`, `step`, `sprint`). |
| `/random`        | Roll deterministic or non-deterministic random integers.                            |

---

## 6. Existing implementations and known gaps

- **Shulker** — Homing bullets, 200 ticks of Levitation, closed-shell armor and arrow immunity exist in `entity/shulker.rs` and `entity/mob/mod.rs` under `pumpkin/src/`.
- **Dispenser** — Special projectile handling including arrows remains incomplete.
- **Shield** — Blocking still needs a check against the attack direction.

The following systems have existing code paths. Individual mechanics may still need work.
- **Redstone & Automation:** Wire, Repeater, Comparator, Piston & Sticky Piston (Slime/Honey BFS + Quasi-Connectivity), Observer, Dispenser (partial), Dropper, Crafter, Hopper, Daylight Detector, Sculk Sensor & Calibrated Sculk Sensor, Copper Bulb, Note Block, Tripwire Hook/String, Target Block, Buttons, Levers, Pressure Plates, Doors/Trapdoors/Fence Gates, TNT (see phase 1).
- **Workstations & Storage:** Crafting Table, Furnace/Smoker/Blast Furnace (see phase 1), Brewing Stand (including Splash & Lingering Potions + Area Effect Clouds), Enchanting Table, Smithing Table (Netherite + Armor Trims), Cartography Table, Beacon (persistent pyramid + AoE), Jukebox, Shulker Box, Ender Chest, Chest/Barrel, Bundle, Signs, Cauldron, Beds/Sleeping.
- **Survival & Combat:** Item durability, Unbreaking, Mending, armor defense/toughness/EPF, Partial shield blocking + Axe 5s shield disable, Totem of Undying, Mace Smash (`density`/`breach`/`wind_burst`), Wind Charge, Ender Pearl, Snowball, Bow/Crossbow/Trident, Elytra + Firework Rocket boosting, Fishing, Hunger/Food, Drowning/Freezing/Fire/Lava/Cactus/Suffocation/Void hazards.
- **Entities, Transport & Mobs:** Boats/Rafts, Minecarts (Standard/Chest/Hopper/Furnace), Horse/Donkey riding + inventory, Armor Stand, Item Frame / Glow Item Frame, Leads, Shearing, Animal feeding/breeding, Villager professions/5-level trades/restock/breeding/Zombie Villager curing, Iron Golem spawning/defense, Raids (Bad Omen waves), 3D A* pathfinding, Bosses (Ender Dragon, Wither, Warden).
- **World Physics:** Natural crop/stem/sapling/cactus/bamboo/kelp/sugar cane/sweet berry/cocoa growth, Bone Meal fertilizing, Water/Lava flow & bucket waterlogging, Fire spread (`doFireTick`), Falling blocks (Sand/Gravel/Anvil).
