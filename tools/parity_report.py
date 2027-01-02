"""Reconcile local comparison drafts, the signed-off ledger and a release build.

This does not connect to a server, run a client or award behavior passes.
"""
import argparse
from collections import Counter
import csv
import hashlib
import json
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
PHASES = tuple(f"V{i:02}" for i in range(1, 41))
REFERENCE_SHA256 = "c17c450c6e72cc51297daa57ce38f800aa01cf022b743daa21a0512d326d894e"
REQUIRED = ("owner", "setup", "observed", "expected", "comparison_rule", "evidence")
STATES = {"open", "mapped", "implemented", "blocked", "failed", "stale",
          "owner-verified", "accepted"}


def rows(path):
    with path.open("r", encoding="utf-8-sig", newline="") as stream:
        for row in csv.DictReader(stream):
            if None in row or None in row.values():
                raise ValueError(f"Malformed row in {path}")
            yield row


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True).strip()


def digest(path):
    with path.open("rb") as stream:
        h = hashlib.sha256()
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(chunk)
        return h.hexdigest()


def rules():
    defaults = json.loads((ROOT / "assets/game_rules.json").read_bytes())
    source = ROOT / "pumpkin/src"
    table = source / "world/gamerules.rs"
    definitions = {key: (field, value) for key, field, value in re.findall(
        r'"(\w+)"\s*=>\s*(\w+)\s*=\s*(\w+),', table.read_text(encoding="utf8"))}
    fields = {field: [] for field, _ in definitions.values()}
    for path in sorted(source.rglob("*.rs")):
        if path == table:
            continue
        for line_no, line in enumerate(path.read_text(encoding="utf8").splitlines(), 1):
            for field in re.findall(r"\.(\w+)\b", line.partition("//")[0]):
                if field in fields:
                    fields[field].append(f"{path.relative_to(ROOT).as_posix()}:{line_no}")
    return {
        "candidate_sites": {key: fields[field] for key, (field, _) in definitions.items()},
        "catalog_size": len(defaults),
        "missing": sorted(defaults.keys() - definitions.keys()),
        "additional": sorted(definitions.keys() - defaults.keys()),
        "different_default": sorted(key for key in defaults.keys() & definitions.keys()
                                    if defaults[key] != definitions[key][1]),
        "no_direct_field_reference": sorted(key for key in defaults.keys() & definitions.keys()
                                            if not fields[definitions[key][0]]),
    }


def packets():
    """Find declarations and potential use sites. Macro expansions need manual review."""
    catalog = json.loads((ROOT / "assets/packets.json").read_bytes())
    registry = {}
    for side in ("server", "client"):
        for path in (ROOT / "pumpkin-protocol/src" / side).rglob("*.rs"):
            source = re.sub(r"(?m)^\s*///.*$", "", path.read_text(encoding="utf8"))
            for const, ty in re.findall(
                r"#\[(?:pumpkin_macros::)?packet\((?:\w+::)*(\w+)\)\]\s*(?:#\[[^\]]+\]\s*)*"
                r"(?:pub(?:\(crate\))?\s+)?(?:struct|enum)\s+(\w+)", source
            ):
                registry.setdefault((side, const), set()).add(ty)
    symbols = {}
    aliases = {}
    for path in sorted((ROOT / "pumpkin/src").rglob("*.rs")):
        for line_no, raw in enumerate(path.read_text(encoding="utf8").splitlines(), 1):
            line = raw.partition("//")[0]
            for name, alias in re.findall(r"\b(\w+) as ([CS]\w+)\b", line):
                aliases.setdefault(name, set()).add(alias)
            if "chunk_light_packet_with_neighbors(" in line:
                symbols.setdefault("CLightUpdate", f"{path.relative_to(ROOT).as_posix()}#{line_no}")
            if line.strip().startswith("use "):
                continue
            for token in re.findall(r"\b(?:[SC][A-Z]\w*|(?:HANDSHAKE|LOGIN|STATUS|CONFIG|PLAY)_\w+)\b", line):
                if (token == line.strip()
                        or re.search(r"\b" + token + r"\s*(?:::|\{|=>|\)|==|\(|\.)", line)
                        or ("::" + token in line and not line.rstrip().endswith(";"))):
                    symbols.setdefault(token, f"{path.relative_to(ROOT).as_posix()}#{line_no}")
    result = []
    for direction, states in catalog.items():
        side = direction.removesuffix("bound")
        for state, names in states.items():
            for index, name in enumerate(names):
                const = f"{state}_{name}".upper()
                types = sorted(registry.get((side, const), ()))
                names_used = types + [const] + sorted(a for t in types for a in aliases.get(t, ()))
                candidates = [symbols[t] for t in names_used if t in symbols]
                result.append({"direction": direction, "state": state, "id": index, "name": name,
                               "types": types, "candidate": next(iter(candidates), None)})
    return result


def report(args):
    head = git("rev-parse", "HEAD")
    dirty = bool(git("status", "--porcelain"))
    required = {}
    totals = Counter()
    for row in rows(args.inventory):
        phase = row["owner"]
        prefix = row["scenario_prefix"]
        identity = "/".join(row[k] for k in ("owner", "pack", "group", "key"))
        if phase not in PHASES or prefix != identity:
            raise ValueError(f"Unknown phase for {prefix}")
        totals[row["pack"], row["group"], row["catalog_status"]] += 1
        for suffix in ("positive", "boundary", "negative"):
            key = f"{prefix}/{suffix}"
            if key in required:
                raise ValueError(f"Duplicate inventory prefix {prefix}")
            required[key] = phase
    baseline = {(r["pack"], r["group"], r["catalog_status"]): int(r["entries"])
                for r in rows(ROOT / "docs/vanilla-catalog-1.21.4.csv")}
    drafts = set()
    for row in rows(args.inventory.with_suffix(".cases.csv")):
        key = row["case_id"]
        if key not in required or key in drafts or not key.endswith("/" + row["fixture"]):
            raise ValueError(f"Unexpected or duplicate draft {key}")
        drafts.add(key)
    missing = len(required) - len(drafts)
    del drafts
    binary = digest(args.binary)
    ledger = {}
    overrides = set()
    for external, path in enumerate([ROOT / "docs/vanilla-evidence-1.21.4.csv", *args.evidence]):
        for row in rows(path):
            key, phase = row["case_id"], row["phase"]
            if external and key not in required:
                raise ValueError(f"Unknown external case {key}")
            if key in ledger:
                base = ledger[key]
                if (not external or key in overrides or base["status"] != "open"
                        or any(base[k] != row[k] for k in ("phase", "catalog", "scenario", "reference"))
                        or any(base[k].strip() for k in ("observed", "evidence", "discrepancy"))):
                    raise ValueError(f"Duplicate or changed scenario {key}")
                overrides.add(key)
            if phase not in PHASES or not key.startswith((phase + "-", phase + "/")):
                raise ValueError(f"Invalid or duplicate ledger key {key}")
            if "/" in key and key not in required:
                raise ValueError(f"Unmapped inventory case {key}")
            required[key] = phase
            ledger[key] = row
    counts = {p: Counter() for p in PHASES}
    for key, phase in required.items():
        row = ledger.get(key)
        state = row["status"] if row else "open"
        if state not in STATES:
            raise ValueError(f"Unknown state for {key}")
        if state in {"accepted", "owner-verified"}:
            if (dirty or row["fork_commit"] != head or row["reference"] != "1.21.4"
                    or row.get("release_sha256", "").strip().lower() != binary):
                state = "stale"
            elif row["discrepancy"].strip() or not all(row[k].strip() for k in REQUIRED):
                state = "blocked"
        counts[phase][state] += 1
    audit = rules()
    packet_map = packets()
    ref = digest(args.jar)
    obstacles = []
    if ref != REFERENCE_SHA256:
        obstacles.append("Reference archive differs from the pinned version")
    if dirty:
        obstacles.append("Source checkout has uncommitted changes")
    if totals != baseline or missing:
        obstacles.append("Catalog counts changed or case drafts are missing")
    if any(audit[k] for k in ("missing", "different_default", "no_direct_field_reference")):
        obstacles.append("Game rule coverage needs review")
    if any(not row["candidate"] for row in packet_map):
        obstacles.append("Unresolved packet source mappings")
    if any(not bucket or any(s != "accepted" for s in bucket) for bucket in counts.values()):
        obstacles.append("Incomplete phase evidence")
    return {
        "revision": head, "source_dirty": dirty, "release_sha256": binary,
        "reference_sha256": ref, "inventory_sha256": digest(args.inventory),
        "inventory_rows": sum(totals.values()), "missing_drafts": missing,
        "ledger_rows": len(ledger), "required_case_count": len(required),
        "phase_statuses": counts, "game_rules_static_scan": audit, "blockers": obstacles,
        "packets": packet_map,
        "decision": "open" if obstacles else "requires independent review"
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--inventory", type=Path, required=True)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--jar", type=Path, required=True)
    parser.add_argument("--evidence", type=Path, action="append", default=[])
    options = parser.parse_args()
    print(json.dumps(report(options), indent=2))
