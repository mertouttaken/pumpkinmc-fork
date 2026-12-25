# Pumpkin 1.21.4 Fix Report

December 18, 2026 · Protocol 769 · `master` · Audit baseline `2f56f0362`

This review started from the vanilla integrations in `85b883c41..2f56f0362` and the inventory, world and networking paths called by that code. The findings below have been fixed in source. Severity levels reflect potential player impact. In-game results have not yet been verified.

## HIGH

| Issue | Applied Fix | Source |
| --- | --- | --- |
| Breaking barrels, furnaces, brewing stands, dispensers or droppers could clear contents prematurely. | Block replacement now uses the shared storage-removal path to drain contents, close viewers and drop real items. | [World](../pumpkin/src/world/mod.rs), [storage](../pumpkin/src/block/storage.rs) |
| A dropper could read a slot, update the world and later decrement a different item from the same slot. | Source selection and single-item reservation happen under the same lock. On a full target, the item returns to its original slot first. | [Dispenser](../pumpkin/src/block/blocks/redstone/dispenser.rs) |
| Automation could write items into an open personal menu or preview slot at the same position. | Target block type, coordinates and inventory identity are validated. Crafter inputs are restricted to slots 0–8. | [Transfer](../pumpkin/src/block/blocks/redstone/dispenser.rs) |
| Closing a crafter refunded its inputs to the player, and restarts could lose them. | Inputs and disabled-slot flags are persisted with the block. The result preview is excluded from saves and drops. | [Persistence](../pumpkin/src/server/furnaces.rs), [menus](../pumpkin/src/net/packet/play.rs) |
| Fall damage hit the same hurt cooldown twice and bypassed the player death path. | Landing was moved onto the player damage path. Rotation-only and ground-only movement packets also resolve landings. | [Survival](../pumpkin/src/entity/survival.rs), [movement](../pumpkin/src/net/packet/play.rs) |
| High enchantment levels could overflow or divide by zero in Unbreaking and Respiration calculations. | Denominators are computed in wider types. Durability processing stops once an item breaks. | [Durability](../pumpkin/src/entity/survival.rs), [projectiles](../pumpkin/src/entity/shots.rs) |
| Concurrent breaking, TNT ignition or falling blocks could overwrite a changed cell or duplicate outputs. | Expected block state is verified under the write lock. Cancelled breaks skip player stats, tool wear and break callbacks. | [World](../pumpkin/src/world/mod.rs), [TNT](../pumpkin/src/block/blocks/tnt.rs), [falling blocks](../pumpkin/src/entity/falling_block.rs) |
| Multiple players could exceed stock limits using a villager's stale offer. | Shared stock, price, output and count are revalidated before payment. Curing bonus does not consume the first offer's stock count. | [Villager](../pumpkin/src/entity/mob/villager.rs), [trading](../pumpkin/src/net/menus.rs) |

## MEDIUM · Automatic Piston

In the local `config/features.toml`, the feature was enabled with a 10-tick delay and sticky piston support disabled. Those local settings were left unchanged. The default crop list includes sugar cane, bamboo, cactus, melon, pumpkin, kelp and kelp plant.

- Repeated neighbor notifications to the same piston could schedule multiple harvests. The first deadline is preserved and pending work is cancelled if no eligible target remains.
- Some growth updates did not send a redstone notification. State changes in the front cell are now tracked as well. Random block updates help rediscover idle farms with no pending work.
- At harvest time, piston type, facing, extension state and target cell are re-read. If breaking is cancelled, the harvest sound is not played.
- After harvesting a melon or pumpkin, the attached stem reverts to a mature stem that can grow fruit again. Cutting kelp preserves water and the growing lower tip.
- The cactus neighbor exception is restricted to an enabled automatic piston facing the cactus.
- Maturity is checked for custom crop entries including wheat, carrots, potatoes, beetroots, sweet berry bushes, Nether wart and cocoa.
- When a plugin cancels breaking a plant pushed by an ordinary piston, movement stops. Neighbor notifications run after the movement plan commits, preventing re-entry into an incomplete movement.

Related code: [piston](../pumpkin/src/block/blocks/redstone/piston.rs), [crops](../pumpkin/src/block/blocks/crops.rs) and [scheduler](../pumpkin-world/src/level.rs).

## MEDIUM · Other Gameplay Behavior

| Area | Change |
| --- | --- |
| Flint and steel & TNT | Removed an early return that made the second use path unreachable. Durability is charged on successful use. Igniting TNT with a fire charge consumes one item. Fixed the final tick calculation for TNT fuses. |
| Buckets | Prior state is verified before replacing water, lava or waterlogged blocks. Reserved buckets are returned on conflict. Waterlogging a lit campfire extinguishes it. |
| Crafter | Disabled slots are shared across viewers, drags, hoppers and comparators. Empty bottles and buckets from crafting remainders are preserved. |
| Damage | Resistance is no longer applied twice. Stronger hits during the hurt interval apply only the difference. Rejected repeat hits do not wear armor. |
| Shields & equipment | Active shield hand is checked. Swapping items stops the old shield effect. Durability reads from item registries. Mending spends remaining XP across multiple eligible items. |
| Falling & physics | Honey, hay bales, beds, slime and Jump Boost are included in landing calculations. Fast falling blocks no longer skip solid surfaces or water encountered by concrete powder. |
| Hunger & respawn | Starvation damage follows live difficulty. Natural regeneration at low saturation was restored. Respawning clears hunger, death timer and temporary effects. World transfers no longer grant free full health. |
| Projectiles | Player-sourced shots respect the PvP gamerule. Shooter type is preserved in flight. Out-of-world ender pearls do not teleport owners to invalid coordinates. |
| Items & experience | Item stacks merge when components match. Dead and spectator players cannot pick up items or XP. The same XP orb cannot award experience twice. |
| Villagers | Breeding was unified onto a single pairing path. Baby and dead villagers cannot open trade menus. Raids do not start on Peaceful difficulty. |
| Game rules | Sleep percentage, mob loot, mob griefing and explosion block drops are wired into their respective paths. Creeper damage uses live difficulty. |

## LOW

- Items with custom components do not auto-fill an empty offhand slot when the main inventory is full.
- Negative death coordinates are floored to the containing block instead of rounded to the nearest integer.
- No-op block writes are not reported as successful changes. Preserving a bubble column returns the water bucket.

## Verification and Limits

Changes touched 34 Rust files. Independent `GPT-6.2-sol` (`xhigh`) review inspected crafter disabled slots, shared villager stock, damage cooldowns, piston re-triggering and bucket lock ordering. A Rust ownership error from reading crop neighbor data twice was caught by both the compiler and review and fixed by borrowing on the first access. Final `cargo check --offline -p pumpkin -j 3`, `rustfmt --check` on changed Rust files and `git diff --check` passed. Cargo emitted only the pre-existing unused-dependency warning for `tauri-winres` in `pumpkin/Cargo.toml`. Per the owner's request, tests, the server and the game were not started.

In-game verification should focus on consecutive harvests, full targets, two players sharing a crafter or villager, post-restart inventories and rejoining after death. Top-side furnace input was supported in this pass; side fuel insertion was added later in Vanilla Phase 1 (see [missing-vanilla-1.21.4.md](missing-vanilla-1.21.4.md)). Automatic pistons keep the existing direct-harvest and sound design. With random updates disabled, older farms without pending work require a neighbor update to be rediscovered.