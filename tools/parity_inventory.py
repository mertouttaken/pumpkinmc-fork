"""Inventory local identifiers and map to owner scenarios. Does not launch either game."""
import argparse
import collections
import csv
import hashlib
import json
import os
from pathlib import Path
import zipfile

ROOT = Path(__file__).resolve().parents[1]
PHASE = {
    "worldgen/biome": 10, "worldgen/noise": 9, "worldgen/density_function": 9,
    "worldgen/noise_settings": 9, "worldgen/configured_carver": 10,
    "worldgen/placed_feature": 11, "worldgen/configured_feature": 11,
    "worldgen/structure_set": 13, "worldgen/structure": 13, "structure": 14,
    "worldgen/template_pool": 14, "worldgen/processor_list": 14,
    "trial_spawner": 19, "loot_table": 20, "dimension_type": 5, "recipe": 28,
    "tags": 8, "advancement": 37, "enchantment": 28, "damage_type": 26,
    "block": 29, "block_state": 29, "block_entity": 30, "item": 27, "entity": 21,
    "attribute": 21, "game_rule": 38, "packet": 34,
}


def load(name):
    return json.loads((ROOT / "assets" / (name + ".json")).read_bytes())


def resource(name):
    parts = name.split("/")
    if parts[0] == "worldgen":
        return "/".join(parts[:2]), "/".join(parts[2:])
    return parts[0], "/".join(parts[1:])


def inventory(path):
    load_groups = set(load("synced_registries"))
    local = {}
    for group, entries in load("synced_registries").items():
        for key, value in entries.items():
            local[group, key] = value
    blocks = load("blocks")
    for block in blocks["blocks"]:
        if block.get("loot_table") is not None:
            local["loot_table", "blocks/" + block["name"]] = block["loot_table"]
    for group, source in [("worldgen/noise", "noise_parameters"),
                          ("worldgen/noise_settings", "chunk_gen_settings")]:
        load_groups.add(group)
        for key, value in load(source).items():
            local[group, key.removeprefix("minecraft:")] = value
    for registry, tags in load("tags").items():
        for tag, members in tags.items():
            if tag.startswith("minecraft:"):
                local["tags", registry + "/" + tag[10:]] = members
    recipes = collections.defaultdict(list)
    for i, row in enumerate(load("recipes")):
        recipes[json.dumps(row, sort_keys=True)].append(i)
    with zipfile.ZipFile(path) as jar:
        version = json.loads(jar.read("version.json"))
        if (version["id"], version["protocol_version"], version["world_version"]) != ("1.21.4", 769, 4189):
            raise ValueError("Expected Java 1.21.4, protocol 769, data version 4189")
        def members(key, path=()):
            if key in path:
                raise ValueError("Circular tag " + key)
            data = json.loads(jar.read("data/minecraft/tags/" + key + ".json"))
            registry = key.split("/", 1)[0]
            if key.startswith("worldgen/biome/"):
                registry = "worldgen/biome"
            for item in data["values"]:
                if not isinstance(item, str):
                    raise ValueError("Optional entry requires registry lookup")
                if item.startswith("#"):
                    ref = registry + "/" + item[1:].removeprefix("minecraft:")
                    yield from members(ref, path + (key,))
                else:
                    yield item.removeprefix("minecraft:")

        for entry in sorted(jar.namelist()):
            if not entry.startswith("data/minecraft/") or not entry.endswith((".json", ".nbt", ".mcmeta")):
                continue
            name = entry[len("data/minecraft/"):]
            pack = "base"
            if name.startswith("datapacks/"):
                _, pack, name = name.split("/", 2)
                if name == "pack.mcmeta":
                    yield pack, "pack", pack, "", "reference-only"
                    continue
                name = name.removeprefix("data/minecraft/")
            group, key = resource(name.rsplit(".", 1)[0])
            state, fork_id = "unmapped", ""
            if pack == "base" and (group, key) in local:
                ours = local.pop((group, key))
                reference = json.loads(jar.read(entry))
                state = "same-json" if ours == reference else "changed-json"
                if group == "tags":
                    try:
                        expected = list(dict.fromkeys(members(key)))
                        actual = [v.removeprefix("minecraft:") for v in ours]
                        state = ("same-expanded-list" if actual == expected else
                                 "different-order" if sorted(actual) == sorted(expected)
                                 else "different-members")
                    except (KeyError, ValueError):
                        state = "unmapped"
                if group == "worldgen/biome" and ours != reference:
                    if all(field in reference and reference[field] == value for field, value in ours.items()):
                        state = "same-synced-subset"
            elif pack == "base" and group == "recipe":
                ids = recipes[json.dumps(json.loads(jar.read(entry)), sort_keys=True)]
                if ids:
                    fork_id, state = ids.pop(), "same-json"
            elif pack == "base" and (group in load_groups or group == "tags" or
                                     (group == "loot_table" and key.startswith("blocks/"))):
                state = "reference-only"
            yield pack, group, key, fork_id, state
        for group, key in sorted(local):
            state, linked = "fork-only", ""
            if group == "loot_table":
                table = local[group, key]
                seq = table.get("random_sequence", "").removeprefix("minecraft:")
                entry = f"data/minecraft/loot_table/{seq}.json"
                if seq and entry in jar.NameToInfo and json.loads(jar.read(entry)) == table:
                    state, linked = "same-json-alias", seq
            yield "base", group, key, linked, state
    for ids in recipes.values():
        for i in ids:
            yield "fork", "recipe", f"row/{i}", i, "unmapped"
    for block in blocks["blocks"]:
        yield "fork", "block", block["name"], block["id"], "unverified"
        for state in block["states"]:
            yield "fork", "block_state", f"{block['name']}/{state['id']}", state["id"], "unverified"
    for i, key in enumerate(blocks["block_entity_types"]):
        yield "fork", "block_entity", key, i, "unverified"
    for name, group in [("items","item"), ("entities","entity"), ("attributes","attribute"), ("game_rules","game_rule")]:
        for key, row in load(name).items():
            yield "fork", group, key, row.get("id","") if isinstance(row,dict) else "", "unverified"
    for direction, states in load("packets").items():
        for state, names in states.items():
            for i, key in enumerate(names):
                yield "fork", "packet", f"{direction}/{state}/{key}", i, "unverified"


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--jar", type=Path, default=Path(os.environ.get("APPDATA",".")) / ".minecraft/versions/1.21.4/1.21.4.jar")
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    summary = collections.Counter()
    rows = list(inventory(args.jar))
    with args.out.open("w", encoding="utf8", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["pack","group","key","fork_id","catalog_status","owner","scenario_prefix","behavior"])
        for pack, group, key, idx, state in rows:
            owner = PHASE.get(group, 8)
            if group == "packet" and "/play/" not in key:
                owner = 33
            phase = f"V{owner:02}"
            writer.writerow([pack, group, key, idx, state, phase, f"{phase}/{pack}/{group}/{key}", "open"])
            summary[pack, group, state] += 1
    with args.out.with_suffix(".summary.csv").open("w", encoding="utf8", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["pack","group","catalog_status","entries"])
        for key, n in sorted(summary.items()):
            writer.writerow([*key, n])
    with args.out.with_suffix(".cases.csv").open("w", encoding="utf8", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["case_id","fixture","setup","compare","status","seed","x","y","z",
                         "day_time","difficulty","rules","players","pack","protocol","data_version",
                         "expected","observed","variation","evidence"])
        for pack, group, key, _, _ in rows:
            phase = PHASE.get(group, 8)
            if group == "packet" and "/play/" not in key:
                phase = 33
            prefix = f"V{phase:02}/{pack}/{group}/{key}"
            if group.startswith("worldgen/") or group == "structure":
                cases = (("positive","eligible biome and valid position","start, bounds, states, entities"),
                         ("boundary","cross chunk edge from both directions","same reference chunk after reload"),
                         ("negative","ineligible placement or disabled set","reference exclusion or fallback"))
            elif group == "loot_table":
                cases = (("positive","valid context and controlled random stream","item counts, components and slots"),
                         ("boundary","minimum and maximum rolls then reload","stack limits and single claim"),
                         ("negative","failed condition or absent context","reference fallback or empty roll"))
            elif group == "packet":
                cases = (("positive","valid negotiated state","fields, ordering and side effects"),
                         ("boundary","legal minimum and maximum fields","round trip and ordering"),
                         ("negative","wrong session phase","reference refusal without state change"))
            else:
                cases = (("positive","register and use entry in active pack","resolution and observed behavior"),
                         ("boundary","serialize and reload at a supported boundary","identity, state and defaults"),
                         ("negative","unavailable reference or invalid prerequisite","reference rejection or fallback"))
            for fixture, setup, compare in cases:
                seed, x, y, z = {
                    "positive": (1, 8, 64, 8),
                    "boundary": (-1, -16, 64, 15),
                    "negative": (42, -1, 64, 0),
                }[fixture]
                writer.writerow([prefix+"/"+fixture, fixture, setup, compare, "open",
                                 seed, x, y, z, 1000, "normal", "defaults", 1,
                                 "base" if pack == "fork" else pack, 769, 4189,
                                 "", "", "review required", ""])
    print(len(rows), "entries. Reference SHA-256", hashlib.sha256(args.jar.read_bytes()).hexdigest())
