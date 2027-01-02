"""Audit criterion shapes against candidate source hooks. No gameplay claims."""
import argparse
from collections import Counter
import csv
import json
from pathlib import Path
import re
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]
PREFIX = "data/minecraft/advancement/"


def hooks():
    events, direct = set(), set()
    for source in (ROOT / "pumpkin/src").rglob("*.rs"):
        code = source.read_text(encoding="utf8")
        events.update(re.findall(r'\.advancement_event\(\s*"([^"]+)"', code))
        direct.update(re.findall(r'\.(?:grant_action|grant_advancement)\(\s*"minecraft:([^"]+)"', code))
        if source.name == "structures.rs" and "unlock_generated_vault" in code:
            direct.update(re.findall(r'"minecraft:(adventure/(?:revaulting|under_lock_and_key))"', code))
    return events, direct


def candidate(name, criterion, events, direct):
    t = criterion["trigger"].removeprefix("minecraft:")
    c = criterion.get("conditions", {})
    if t == "impossible":
        return "manual"
    if t == "inventory_changed" and "occupied" in c.get("slots", {}):
        return "occupied slots"
    if t == "inventory_changed":
        return "inventory" if c.keys() == {"items"} and all(
            set(i) == {"items"} for i in c["items"]) else ""
    if t in ("enter_block", "tick", "changed_dimension"):
        return "periodic"
    if t == "recipe_unlocked":
        return "recipe API"
    if t == "location" and name not in direct:
        if name == "story/follow_ender_eye":
            return "generated bounds"
        if "biomes" in c["player"][0]["predicate"].get("location", {}):
            return "biome lookup"
    if t == "effects_changed" and set(c) == {"effects"}:
        return "effect set"
    if name in direct and (name not in ("adventure/root", "adventure/kill_a_mob")):
        return "action"
    if t == "bred_animals" and set(c) == {"parent", "partner"}:
        if all(len(group) == 1 and set(group[0]["predicate"]) == {"type"} for group in c.values()):
            return "parent species"
    if t not in events or len(c) > 1:
        return ""
    if not c:
        return t
    if t in ("construct_beacon", "villager_trade"):
        return t
    if t in ("consume_item", "filled_bucket", "used_totem", "shot_crossbow", "fishing_rod_hooked"):
        return t if set(c.get("item", {})) == {"items"} else ""
    if t in ("player_killed_entity", "tame_animal", "summoned_entity", "bred_animals"):
        predicates = c.get("child" if t == "bred_animals" else "entity", [])
        return t if len(predicates) == 1 and set(predicates[0].get("predicate", {})) == {"type"} else ""
    if t == "placed_block":
        tests = c["location"]
        if len(tests) == 1 and tests[0]["condition"] == "minecraft:block_state_property" and "properties" not in tests[0]:
            return t
    if t == "player_hurt_entity" and name in ("adventure/shoot_arrow", "adventure/throw_trident"):
        return t
    if t == "recipe_crafted" and c.get("recipe_id", "").endswith("_smithing_trim"):
        return t
    return ""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--jar", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    events, direct = hooks()
    totals = Counter()
    with ZipFile(args.jar) as archive, args.output.open("w", encoding="utf8", newline="") as out:
        rows = csv.writer(out, lineterminator="\n")
        rows.writerow(("id", "state", "covered_groups", "required_groups", "candidate_sources", "missing_trigger_types"))
        for path in sorted(archive.namelist()):
            if not path.startswith(PREFIX) or not path.endswith(".json"):
                continue
            name = path[len(PREFIX):-5]
            data = json.loads(archive.read(path))
            sources = {k: candidate(name, c, events, direct) for k, c in data["criteria"].items()}
            requirements = data["requirements"]
            covered = sum(any(sources[k] for k in group) for group in requirements)
            missing = sorted({data["criteria"][k]["trigger"].removeprefix("minecraft:")
                              for k, source in sources.items() if not source})
            state = "candidate" if covered == len(requirements) else "partial" if covered else "open"
            if set(sources.values()) == {"manual"}:
                state = "manual"
            if name.startswith("recipes/") and state == "candidate" and not any(
                    s not in ("recipe API", "") for s in sources.values()):
                state = "API only"
            totals[name.split("/")[0], state] += 1
            rows.writerow((name, state, covered, len(requirements), " ".join(sorted(set(sources.values()) - {""})),
                           " ".join(missing)))
    print(f"{sum(totals.values())} definitions. Candidate means source path only.")
    for (group, state), count in sorted(totals.items()):
        print(group, state, count)


if __name__ == "__main__":
    main()
