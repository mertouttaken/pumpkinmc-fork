//! Bounded directory-pack overrides for generated containers.
//! Reject unsupported tables as a whole, never silently drop a function.
use super::{Item, ItemStack, StructureMarker};
use pumpkin_util::random::{RandomImpl, legacy_rand::LegacyRand};
use serde_json::Value;
use std::{collections::HashMap, sync::LazyLock};
struct Entry {
    weight: i32,
    item: Option<Item>,
    count: (i32, i32),
}
struct Pool {
    rolls: (i32, i32),
    entries: Vec<Entry>,
    weight: i32,
}
const TABLES: &[(&str, &str)] = &[
    ("buried_treasure", "buried_treasure"),
    ("mansion", "woodland_mansion"),
    ("pyramid", "desert_pyramid"),
    ("jungle_pyramid", "jungle_temple"),
    ("dungeon", "simple_dungeon"),
    ("minecart", "abandoned_mineshaft"),
    ("ship_map", "shipwreck_map"),
    ("ship_supply", "shipwreck_supply"),
    ("ship_treasure", "shipwreck_treasure"),
    ("igloo", "igloo_chest"),
    ("outpost", "pillager_outpost"),
    ("ruined_portal", "ruined_portal"),
    ("stronghold", "stronghold_corridor"),
    ("library_stronghold", "stronghold_library"),
    ("fortress", "nether_bridge"),
    ("end_city", "end_city_treasure"),
    ("bastion", "bastion_treasure"),
    ("ancient_city", "ancient_city"),
    ("weaponsmith", "village/village_weaponsmith"),
    ("toolsmith", "village/village_toolsmith"),
    ("armorer", "village/village_armorer"),
    ("trial_supply", "trial_chambers/supply"),
    ("vault", "trial_chambers/reward"),
    ("ominous_vault", "trial_chambers/reward_ominous"),
];
fn integer(v: &Value, max: i32) -> Option<i32> {
    let n = v.as_f64()?;
    (n.fract() == 0. && n >= 0. && n <= f64::from(max)).then_some(n as i32)
}
fn range(v: &Value, max: i32) -> Option<(i32, i32)> {
    if let Some(n) = integer(v, max) {
        return Some((n, n));
    }
    if v["type"] != "minecraft:uniform" {
        return None;
    }
    let (a, b) = (integer(&v["min"], max)?, integer(&v["max"], max)?);
    (a <= b).then_some((a, b))
}
fn plain(v: &Value) -> bool {
    v.is_null() || v.as_array().is_some_and(Vec::is_empty)
}
fn parse(v: &Value) -> Option<Vec<Pool>> {
    if !plain(&v["functions"]) {
        return None;
    }
    let mut pools = vec![];
    for p in v["pools"].as_array()? {
        if !plain(&p["conditions"])
            || !plain(&p["functions"])
            || pools.len() >= 64
            || (!p["bonus_rolls"].is_null() && p["bonus_rolls"].as_f64() != Some(0.))
        {
            return None;
        }
        let rolls = range(&p["rolls"], 128)?;
        let mut entries = vec![];
        let mut weight = 0i32;
        for row in p["entries"].as_array()? {
            if !plain(&row["conditions"]) || entries.len() >= 1024 || row.get("quality").is_some() {
                return None;
            }
            let item = match row["type"].as_str()? {
                "minecraft:empty" => None,
                "minecraft:item" => Some(Item::from_registry_key(
                    row["name"].as_str()?.strip_prefix("minecraft:")?,
                )?),
                _ => return None,
            };
            let w = if row["weight"].is_null() {
                1
            } else {
                integer(&row["weight"], 1000000)?
            };
            let mut count = (1, 1);
            if !plain(&row["functions"]) {
                let [f] = row["functions"].as_array()?.as_slice() else {
                    return None;
                };
                if f["function"] != "minecraft:set_count"
                    || !plain(&f["conditions"])
                    || f["add"] == true
                {
                    return None;
                }
                count = range(&f["count"], 1024)?;
            }
            entries.push(Entry {
                weight: w,
                item,
                count,
            });
            weight = weight.checked_add(w)?;
        }
        if weight <= 0 {
            return None;
        }
        pools.push(Pool {
            rolls,
            entries,
            weight,
        });
    }
    Some(pools)
}
static PACKS: LazyLock<HashMap<&'static str, Vec<Pool>>> = LazyLock::new(|| {
    let mut result = HashMap::new();
    let cfg = &pumpkin_config::BASIC_CONFIG;
    if cfg.generation_packs.is_empty() {
        return result;
    }
    let Ok(root) = cfg.get_world_path().join("datapacks").canonicalize() else {
        return result;
    };
    for pack in &cfg.generation_packs {
        if pack == "."
            || pack == ".."
            || pack.is_empty()
            || !pack
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
        {
            continue;
        }
        let Ok(base) = root.join(pack).canonicalize() else {
            continue;
        };
        if !base.starts_with(&root) {
            continue;
        }
        for &(key, path) in TABLES {
            let Ok(file) = base
                .join("data/minecraft/loot_table/chests")
                .join(format!("{path}.json"))
                .canonicalize()
            else {
                continue;
            };
            if !file.starts_with(&base)
                || !file
                    .metadata()
                    .is_ok_and(|m| m.is_file() && m.len() <= 1048576)
            {
                continue;
            }
            let table = std::fs::read(file)
                .ok()
                .and_then(|data| serde_json::from_slice(&data).ok())
                .and_then(|v| parse(&v));
            if let Some(table) = table {
                result.insert(key, table);
            } else {
                log::warn!("Ignoring unsupported chest loot table {pack}/{path}");
            }
        }
    }
    result
});
pub(super) fn generate(m: &StructureMarker) -> Option<Vec<Option<ItemStack>>> {
    let pools = PACKS.get(m.kind.as_str())?;
    let mut rng = LegacyRand::from_seed(m.seed as u64);
    let mut slots = vec![None; 27];
    let mut free: Vec<usize> = (0..27).collect();
    for pool in pools {
        let (lo, hi) = pool.rolls;
        for _ in 0..lo + rng.next_bounded_i32(hi - lo + 1) {
            let mut ticket = rng.next_bounded_i32(pool.weight);
            let entry = pool.entries.iter().find(|e| {
                ticket -= e.weight;
                ticket < 0
            })?;
            let Some(item) = &entry.item else { continue };
            let (a, b) = entry.count;
            let mut count = a + rng.next_bounded_i32(b - a + 1);
            while count > 0 && !free.is_empty() {
                let n = count.min(i32::from(item.components.max_stack_size).max(1));
                let at = free.swap_remove(rng.next_bounded_i32(free.len() as i32) as usize);
                slots[at] = Some(ItemStack::new(n as u8, item.clone()));
                count -= n;
            }
            if free.is_empty() {
                return Some(slots);
            }
        }
    }
    Some(slots)
}
