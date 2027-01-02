# Java 1.21.4 game rule follow-up

The fork registers 52 catalog rules and retains the extra `pvp` setting. This table describes the 22 fields the previous source scan could not trace. Each now has a runtime use. This is a source review. No gameplay result or compatibility percentage is implied. The [evidence ledger](vanilla-evidence-1.21.4.csv) contains paired comparison instructions for each rule.

## Configuration and persistence

Use `/gamerule <name>` for the effective value and `/gamerule <name> <value>` to change it. The server shares the Overworld rules across dimensions. `pumpkin-gamerules-v1.json` is written during world saves. Existing server settings still apply. For example, command logging requires console logging, and the spawn scheduler honors the main mob spawning rule.

Command block execution is disabled by default. To opt in on a trusted world, set `enable_command_block = true` in `config/configuration.toml` and restart. Stored commands execute with permission level two. Console-only commands remain inaccessible. Output, allowed chain length and branch count are separate controls. The block dispatcher recognizes a limited `execute as @a run ...` form with standalone `@s` substitution. It does not implement the general Java execute grammar.

## Runtime coverage

| Phase | Rule | Catalog default | Current behavior |
| --- | --- | --- | --- |
| V37 | `announceAdvancements` | `true` | First grants for story and adventure tasks, goals and challenges can announce to players in the current world. Root unlocks are quiet. |
| V20 | `blockExplosionDropDecay` | `true` | Block explosions use an independent drop decay choice. Beds outside the Overworld and charged anchors outside the Nether can now explode. |
| V36 | `commandBlockOutput` | `true` | Command block feedback is routed to local operators when enabled. |
| V25 | `disableElytraMovementCheck` | `false` | Gliding uses its own displacement allowance and check override. |
| V25 | `disablePlayerMovementCheck` | `false` | The movement speed correction uses tick origin and velocity. |
| V24 | `disableRaids` | `false` | A village encounter converts Bad Omen, waits for Raid Omen, then schedules difficulty-dependent waves. The raid bar tracks the admitted wave members. Disabling clears the encounter and removes its bar. |
| V22 | `doInsomnia` | `true` | Rest time persists on the player. Night and storm attempts can create phantoms above exposed players. Sleep and death clear the counter. |
| V22 | `doPatrolSpawning` | `true` | Overworld patrol attempts check day, nearby villagers and difficulty. |
| V22 | `doTraderSpawning` | `true` | A separate Overworld timer and escalating chance gate trader attempts. |
| V32 | `doVinesSpread` | `true` | Random ticks can extend ordinary vines downward with inherited horizontal attachments. |
| V22 | `doWardenSpawning` | `true` | Stepping onto a summon-capable shrieker accumulates warnings. Nearby Wardens, cooldown and difficulty restrict summoning. |
| V23 | `forgiveDeadPlayers` | `true` | On death, clear recent player-hit credit on selected neutral mobs when enabled. |
| V18 | `globalSoundEvents` | `true` | End portal completion and dragon death switch between dimension-wide and local event delivery. |
| V38 | `logAdminCommands` | `true` | Command logging also consults the shared rule when console logging is enabled. |
| V36 | `maxCommandChainLength` | `65536` | Directional command chains have a configurable traversal bound and cycle protection. |
| V36 | `maxCommandForkCount` | `65536` | Block dispatch checks the branch count for the supported execute as @a run form. |
| V26 | `maxEntityCramming` | `24` | A spatial index counts overlapping living entities and samples cramming damage. Zero disables it. |
| V36 | `sendCommandFeedback` | `true` | Player command replies consult the shared rule. |
| V07 | `spawnChunkRadius` | `2` | Overworld preloading uses the configured inner square and refreshes on rule or world spawn changes. |
| V05 | `spawnRadius` | `10` | Up to 32 distinct surface samples near the anchor are checked before falling back to the safe spawn search. |
| V07 | `spectatorsGenerateChunks` | `true` | Spectator view requests can omit chunks absent from the loaded cache. |
| V23 | `universalAnger` | `false` | A recently hit Enderman can acquire a different eligible player without a new stare. |

## Limits that affect existing worlds

- Village detection currently uses nearby villagers. The trader schedule, patrol schedule and shrieker warnings are transient. Only one raid can run at a time. Raid captains, mounts, variable wave additions, village POIs, gifts, patrol leaders, trader caravans and indirect vibrations require further work. A wave requires observed deaths for all admitted members. Unloaded entities cannot trigger victory. A permanently removed member without a death event can stall a wave until the encounter times out.
- A Nether anchor consumes a charge only after a supported landing is found. Invalid anchors fall back to the Overworld. Older player files without an anchor marker keep their existing bed or forced spawn. Compare landing safety and remaining charges on copies of both dimensions.
- The spawn cache holds the inner square, with side length `2 * radius - 1` for positive values. Large radii increase startup work. Spectator filtering currently distinguishes loaded chunks from the rest. Loading previously saved terrain without generating new chunks still needs a separate path.
- Movement checks use a per-tick displacement budget. Neither movement rule disables malformed-packet checks. Full movement physics, entity eligibility for crowding, neutral anger memory and cross-dimension feedback need reference comparisons.
- The [V01–V40 roadmap](vanilla-parity-1.21.4.md) remains open. Review at least one enabled, disabled and boundary case before assigning any behavioral status.

## Raid and advancement follow-up

- A live wave counts admitted entity UUIDs only. The bar uses their remaining health and the countdown between groups. Unrelated witches do not delay completion. The wave, current member identities and credited deaths are stored together with saved mobs. See the [save format and recovery notes](raid-advancements-1.21.4.md).
- An online participant with a credited raid kill can receive Hero of the Village on victory. Trade menus and server-side validation both recalculate the first ingredient discount. The first hero advancement awards 100 XP. The hero effect and the one-time advancement have separate lifetimes.
- The story tree now has a root and fifteen tasks. The root checks for a crafting table. Existing saves keep their previously granted root. Inventory checks include armor and offhand and run periodically, so short-lived items may be missed. Dimension checks observe current location. The stronghold check uses the fork's generated site bounds and may differ from actual occupied pieces, especially in imported worlds.
- The fallback adventure tree has three entries. With the local 1.21.4 archive, the server reads the advancement catalog at startup. Some triggers, predicates and cross-world announcements remain open. See the [criterion review](raid-advancements-1.21.4.md).
