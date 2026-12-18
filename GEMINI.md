# A practical guide to reviewing vanilla changes

Gemini, this fork targets **Minecraft Java 1.21.4, protocol 769**. Start with [project memory](memory.md), the [survival and automation audit](docs/vanilla-audit-1.21.4.md) and the [vanilla backlog](docs/missing-vanilla-1.21.4.md). Check the current branch and diff before trusting a status in any report.

One habit will save you the most trouble here. **Follow one player action all the way to the next action.** A player takes an enchanted sword, closes the menu, opens it again and uses the sword. A piston harvests a pumpkin, retracts and waits for the next fruit. If you stop at the first successful packet or block change, you miss where many of our regressions happened.

## Before editing

1. Describe one ordinary case with exact starting and ending quantities. Include the cursor, XP, durability, inventory slots, block state and any dropped items that matter.
2. Change one condition. Make the inventory full, cancel a break, let a hopper extract the output, or let another player act while an async call is pending. Write down what must remain unchanged.
3. Find the code that accepts the action, the code that changes authoritative state and the code that sends or saves the result. Search for every caller of the shared helper, including automation.
4. Check the bundled data for this version. A registry entry proves that a name exists. To establish gameplay support, find a reachable action that reads the entry and applies its effect.

Use the severity labels below to prioritize real consequences. State the trigger, the observable result and the evidence. If you suspect a problem, look for a guard farther down the call chain before reporting it as confirmed.

## High risk — item ownership and duplication

### Reserve the item before an asynchronous action

The [dispenser and dropper](pumpkin/src/block/blocks/redstone/dispenser.rs) once copied a stack, performed world operations and decremented the original slot later. A player could replace the stack during the wait. That allowed the action to spend a different item.

- Select the source and reserve one item under the same inventory lock. Release the lock before calling into the world.
- On failure, return the reserved item to the original slot if compatible. If it changed, try a compatible stack or a free slot. Follow the existing fallback for an item that cannot be returned.
- Preserve component patches, including custom names, enchantments and damage. Account for empty bottles, buckets and crafting remainders.
- Read [ItemStack equality](pumpkin-world/src/item/mod.rs). It compares item ID and component patch. Check counts separately. One emerald can compare equal to a stack priced at twenty emeralds.

**Review exercise.** A dropper starts with three named items. The target fills while the dropper is waiting. Locate all three items after the failure. Then repeat the reasoning with the original slot replaced by a different stack. If you cannot account for every item, fix the transaction before adding sound or particles.

### Identify the owner of each slot

Read [container clicks](pumpkin/src/net/container.rs), [special menus](pumpkin/src/net/menus.rs), [menu cleanup](pumpkin/src/net/packet/play.rs) and [block storage](pumpkin/src/block/storage.rs) together.

| Object | Stored state | What happens on close or removal |
| --- | --- | --- |
| Anvil or grindstone | Temporary inputs in slots 0 and 1 | Return remaining inputs on close. Discard the preview in slot 2. |
| Crafter | Block-owned slots 0 through 8 and disabled-slot flags | Keep the inputs when a viewer leaves. Exclude preview slot 9 from transfers, refunds, drops and saves. |
| Furnace family | Input, fuel, real output, timers and recipe counts | Keep contents on close. Drain contents and outstanding XP once on block removal. |
| Villager | Shared stock and experience, with temporary payment slots per viewer | Revalidate the offer at payment time. Return unused payments on close. |

A furnace and an anvil both show an item in slot 2. Only the furnace has already produced that item. Treating both slots alike can either duplicate the preview or destroy a real output.

Check mouse clicks, shift-clicks, hotbar and offhand swaps, double-click collection, drag completion, dropping, disconnects and block removal. A restriction in the ordinary click branch leaves every other route to be examined. For shared inventories, follow hopper and dropper transfers, comparator updates and the second viewer's screen as well.

### Revalidate after waiting

Phase 1 exposed a race between removing a furnace and taking its output. A task could hold a reference to a menu after the server had removed it from the registry. Once the menu lock is acquired, confirm that the player still has the same open container and that the registry still points to that exact storage object. A new furnace at the same coordinates is a different inventory.

Watch the order of locks. A removal task may already hold the registry write lock while waiting for the menu. Waiting for the registry again with the menu locked can deadlock. See the retry pattern in [handle_click_container](pumpkin/src/net/container.rs). Likewise, clone the world's `Arc` and release the read guard before calling a helper that may acquire the same lock again. A queued writer can block the second read.

## High risk — world changes and damage

### Commit the block change before its side effects

A plugin can cancel a break. A neighbor update can move a block. Another player can replace it. When success depends on the old state, use [replace_block_state or break_if_unchanged](pumpkin/src/world/mod.rs) and inspect the result.

- A cancelled break must leave drops, statistics, durability and success sounds untouched.
- Prime TNT once after successfully removing the expected TNT block. Check the departure and landing positions separately for falling blocks.
- Schedule a Frost Walker thaw only after replacing exposed source water. The [scheduled callback](pumpkin/src/block/blocks/frosted_ice.rs) must leave a replacement block alone.
- An anvil can change from intact to chipped to damaged while the menu stays open. Preserve facing. Recognize all three variants when closing viewers after breakage. Never let a stale menu operate on air.

### Assign one owner to each damage calculation

Trace [Player](pumpkin/src/entity/player.rs), [LivingEntity](pumpkin/src/entity/living.rs) and [survival](pumpkin/src/entity/survival.rs). We previously checked the hurt cooldown twice and rejected the first fall hit. We also applied Resistance twice.

| Input | Expected reasoning |
| --- | --- |
| 10 damage with Resistance I and no other reduction | One reduction leaves 8. A result of 6.4 exposes a second reduction. |
| Hits of 4 and 7 within the same protected interval | The second calculation starts from the difference of 3. A rejected hit should cause no armor wear. |
| Piercing arrow against a shield | Bypass the shield check for this hit. Preserve game rules, armor, absorption, totems and death handling. |
| Blast against a target behind a wall | Sample cover before destroying the wall. Evaluate knockback independently of whether the damage cooldown accepts the hit. |

Keep player damage on the player path. Directly reducing health can skip death drops, combat tracking, absorption and totems. Separate mob griefing from entity damage and consult the correct explosion drop-decay rule for the source.

## Medium risk — enchanting and repair

### Use one calculation for the preview and payment

See [repair.rs](pumpkin/src/entity/enchanting/repair.rs). Calculate the output, level cost, material count and refund from the current inputs. Reserve the destination before consuming anything. Recompute under the menu lock when the result is taken. An earlier preview is a convenience for the client.

- Enchanted books store enchantments in component 33. Active enchantments use 10. Prior work uses 17. Read variable-length integers and preserve unrelated patches. A level of 255 is representable. Widen before adding one, dividing or taking a remainder.
- Check supported items and exclusivity in both directions. Equal levels promote up to the registry maximum. Different levels keep the stronger one. Use the book discount only where it applies.
- For a tool with 100 maximum durability and 41 damage, two repair materials suffice. If five were supplied, three must remain. Check the 39 and 40 level boundary separately from rename-only and Creative behavior.
- A grindstone keeps curses. Compute XP from removed enchantments, exclude curses and issue the refund once when the output is taken. With two matching tools, account for the 5% durability bonus. Check a book that loses its last stored enchantment.

For [librarian trades](pumpkin/src/entity/mob/villager.rs), the menu, network offer and shared stock validator must agree on the price and reward. Reopening the same villager should preserve the offered enchantment. Trace both the emeralds and the book through selection, payment and close. Check a second viewer who still sees the last available trade after somebody else buys it.

### Follow an enchantment into the code that consumes it

These are concrete findings from the Phase 2 review. Use them as examples when looking at the next feature.

| What looked correct at first | What the review found | What to inspect next time |
| --- | --- | --- |
| Knockback level increased the attack strength | [Combat](pumpkin/src/entity/combat.rs) collapsed all higher strengths into one impulse for walking mobs. | Compare the actual velocity for levels I and II, with and without sprinting. Inspect both client and server movement. |
| Fire Aspect and Flame started a timer | Fire-immune mobs could burn. | Check the entity type before ignition and follow extinguishing, timer expiry and visual flags. |
| Thorns worked in melee | Ranged attackers escaped retaliation. A reflected kill could lose player credit. | Resolve the shooter, apply retaliation after a successful hit and follow the kill into loot and XP. Avoid reflecting the reflection. |
| Multishot launched three arrows | The crossbow spent durability for one. | Count ammunition, wear rolls and recoverable projectiles separately. Three arrows use one ammunition item, three wear rolls and at most one recoverable arrow. |
| Sweeping Edge damaged nearby targets | Fast horizontal movement still allowed sweeping. | Check attack classification, friendly targets, PvP settings and distance before applying area damage. Slow the attacker once per swing. |

Inspect [projectiles](pumpkin/src/entity/shots.rs) across multiple ticks. A piercing arrow must remember earlier targets so that several collision samples inside one hitbox count as one hit. Riptide must leave the trident in hand. Check rain exposure, dry use, the spin window and the first collision. For Channeling, distinguish a visible bolt from damage, ignition, lightning-rod power and mob transformations. Report the portions implemented separately.

Be willing to retract a finding. We suspected that a stored Looting level could reward an environmental kill long after player credit expired. The [reward calculation](pumpkin/src/entity/mob/drops.rs) already set the bonus to zero without player credit. Clearing the stored value is useful cleanup. The original claim of extra drops was unsupported.

## Medium risk — automation, furnaces and loot

### Follow the second harvest

Read the [piston](pumpkin/src/block/blocks/redstone/piston.rs), [crop](pumpkin/src/block/blocks/crops.rs) and [scheduler](pumpkin-world/src/level.rs) code as one cycle.

1. Repeated neighbor notifications should leave a single pending harvest without postponing it indefinitely.
2. Cancel obsolete work when the crop disappears. At execution, recheck piston direction, extension and the crop in front.
3. Avoid re-entering a powered piston midway through a movement plan. Respect the feature switch for automatic harvesting.
4. After harvesting a melon or pumpkin, find the path that lets its stem produce again. After cutting kelp, find the new growing tip.
5. For flint and steel, search every early return in [item use](pumpkin/src/net/packet/play.rs). Trace TNT, campfires, ordinary ignition and failed placement. Charge durability exactly once on success.

### Keep furnace state and rewards together

Read [furnace processing](pumpkin/src/block/blocks/furnace.rs) alongside [recipe expansion](pumpkin/src/net/recipes.rs). Save slots, burn time, cook progress and recipe counts in one consistent snapshot. A hopper taking output must leave earned XP available. When several inputs share a recipe, aggregate production before fractional XP rounding. Oak and birch logs are a useful example.

Check fuel from the side, input from above and extraction from below. Prioritize output over an empty bucket. Follow wet sponge and lava bucket remainders. After each change, check the comparator and other viewers. For block loot, follow the condition from the [generator](pumpkin-data/build/block.rs) to the [runtime evaluator](pumpkin/src/block/mod.rs). A correct evaluator cannot recover a tool predicate the generator discarded.

## Before handing the work back

- Inspect `git status --short`, `git diff` and the staged diff. Review new files explicitly. Keep local settings, worlds, build output and unrelated notes out of the commit.
- The owner handles gameplay testing. Until that instruction changes, leave tests, the server and the game stopped. Use source review, `cargo check --offline -p pumpkin -j 3`, `rustfmt --edition 2024 --config skip_children=true --check` with the changed Rust paths, and `git diff --cached --check` for staged changes.
- Follow [the phase workflow](memory.md). Once implementation is complete, request independent GPT-6.2-sol review at xhigh effort. Resolve confirmed defects, repeat the relevant checks and report **YÜKSEK** (high), **ORTA** (medium) and **DÜŞÜK** (low) findings. Use an English commit subject and body, push the completed phase to `origin/master` and verify the remote commit ID.
- Give the owner an honest account of what changed, what evidence you have and what remains uncertain. A timed frost thaw still differs from light-based aging. A compilation check cannot show how a client renders an animation. List those limits where the next person will see them.

If you are unsure how to describe a change, write one short paragraph about a player who could reproduce the old problem. Explain what went wrong, what now prevents it and which part still needs gameplay verification. That is the most useful handoff you can give the next developer.
