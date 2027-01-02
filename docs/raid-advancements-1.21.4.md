# Raid saves and advancement review for Java 1.21.4

## Save format and recovery

The server writes the usual JSON array to `pumpkin-mobs-v1.json` when there is no raid. During a raid the same checkpoint entry contains an object with `mobs` and `raid_v1`. This is a format change. An older executable cannot read the object. Roll back using a matched pre-upgrade world and executable, or let the encounter end and save again before downgrading.

The object holds the center, wave, omen owner, amplifier, countdowns in ticks, retries, initial wave health, current member UUIDs, death credits, heroes and outcome. Live wave members bypass ordinary mob filtering. Dead members retain their kill credit without spawning again. The server recreates the bar for eligible clients instead of restoring network connection state.

- The loader validates member identity, kind and state, coordinates, counters and timers. Missing live members can prevent a save or restore. Keep the last complete checkpoint if the server reports a save failure.
- A pending omen waits for its owner while the deadline permits. The effect resumes when that player returns. A finished raid restores its result display without issuing a second victory award.
- Only one raid per Overworld is tracked. Unloading without a recorded death can still stall the wave. A simultaneous change during autosave may fail validation. The mob file and player files are separate, so a crash between writes still needs comparison.

## Local catalog

At startup, the server reads the archive selected by `PUMPKIN_JAVA_1214`, defaulting to `%APPDATA%\.minecraft\versions\1.21.4\1.21.4.jar`. Only advancement and recipe JSON is requested. No archive is stored in the repository. A missing or incompatible source uses the earlier built-in story and adventure tasks. Check startup logs on any machine with a different account or installation path.

The local reference contains 1,481 definitions, including 1,359 recipe entries. The 1,370 recipe files were compared to the project's local recipe data by JSON content. A matching recipe ID does not imply that the workstation can display or craft the output. The recipe root has an impossible trigger. It is kept separate from normal gameplay triggers.

The loader supplies parent links, client requirements, translated titles, frames and basic icons. The display layout is calculated locally. Some icon components are omitted. Progress is saved by criterion. At least one criterion must be present in each requirement group before granting the reward. Existing recognized built-in tasks keep their prior credit.

## Static review

From the source root, run this without starting the game or the server.

```powershell
python tools/advancement_review.py --jar "$env:APPDATA\.minecraft\versions\1.21.4\1.21.4.jar" --output ../build/advancement-review.csv
```

The script matches criterion shapes to known code paths. It does not establish trigger timing, reachability, correct rewards, packet handling or player-visible equivalence. It can overstate support where an underlying action is incomplete. In particular, inventory and biome observations are periodic, dimension checks use the current location, the stronghold check uses generated bounds, and the beacon check runs when configuring it. The recipe book still depends on the fork's subset of supported recipe displays.

| Section | Candidate | Partial | Open | Manual |
| --- | ---: | ---: | ---: | ---: |
| adventure | 20 | 1 | 23 | 0 |
| end | 7 | 0 | 2 | 0 |
| husbandry | 18 | 0 | 11 | 0 |
| nether | 16 | 0 | 8 | 0 |
| recipes | 1358 | 0 | 0 | 1 |
| story | 16 | 0 | 0 | 0 |

## Missing or partial paths

| Advancement | Review state | Missing trigger types |
| --- | --- | --- |
| `adventure/arbalistic` | open | killed_by_arrow |
| `adventure/avoid_vibration` | open | avoid_vibration |
| `adventure/blowback` | open | player_killed_entity |
| `adventure/brush_armadillo` | open | player_interacted_with_entity |
| `adventure/bullseye` | open | target_hit |
| `adventure/craft_decorated_pot_using_only_sherds` | open | recipe_crafted |
| `adventure/crafters_crafting_crafters` | open | crafter_recipe_crafted |
| `adventure/fall_from_world_height` | open | fall_from_height |
| `adventure/honey_block_slide` | open | slide_down_block |
| `adventure/kill_mob_near_sculk_catalyst` | open | kill_mob_near_sculk_catalyst |
| `adventure/lighten_up` | open | item_used_on_block |
| `adventure/lightning_rod_with_villager_no_fire` | open | lightning_strike |
| `adventure/minecraft_trials_edition` | open | location |
| `adventure/read_power_of_chiseled_bookshelf` | open | placed_block |
| `adventure/salvage_sherd` | partial | player_generates_container_loot |
| `adventure/sniper_duel` | open | player_killed_entity |
| `adventure/spyglass_at_dragon` | open | using_item |
| `adventure/spyglass_at_ghast` | open | using_item |
| `adventure/spyglass_at_parrot` | open | using_item |
| `adventure/two_birds_one_arrow` | open | killed_by_arrow |
| `adventure/very_very_frightening` | open | channeled_lightning |
| `adventure/voluntary_exile` | open | player_killed_entity |
| `adventure/who_needs_rockets` | open | fall_after_explosion |
| `adventure/whos_the_pillager_now` | open | killed_by_arrow |
| `end/find_end_city` | open | location |
| `end/levitate` | open | levitation |
| `husbandry/allay_deliver_cake_to_note_block` | open | allay_drop_item_on_block |
| `husbandry/allay_deliver_item_to_player` | open | thrown_item_picked_up_by_player |
| `husbandry/complete_catalogue` | open | tame_animal |
| `husbandry/feed_snifflet` | open | player_interacted_with_entity |
| `husbandry/kill_axolotl_target` | open | effects_changed |
| `husbandry/leash_all_frog_variants` | open | player_interacted_with_entity |
| `husbandry/remove_wolf_armor` | open | player_interacted_with_entity |
| `husbandry/repair_wolf_armor` | open | player_interacted_with_entity |
| `husbandry/ride_a_boat_with_a_goat` | open | started_riding |
| `husbandry/silk_touch_nest` | open | bee_nest_destroyed |
| `husbandry/whole_pack` | open | tame_animal |
| `nether/distract_piglin` | open | player_interacted_with_entity thrown_item_picked_up_by_entity |
| `nether/find_bastion` | open | location |
| `nether/find_fortress` | open | location |
| `nether/loot_bastion` | open | player_generates_container_loot |
| `nether/return_to_sender` | open | player_killed_entity |
| `nether/ride_strider` | open | item_durability_changed |
| `nether/ride_strider_in_overworld_lava` | open | ride_entity_in_lava |
| `nether/uneasy_alliance` | open | player_killed_entity |
