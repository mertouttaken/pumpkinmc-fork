use super::{
    Item, ItemStack, LazyLock, RULES, Rng, SeedableRng, StdRng, Value, conflict, roll, tagged,
};
use crate::entity::survival::{durability_limit, get_item_damage, set_item_damage};
use pumpkin_registry::SYNCED_REGISTRIES;
use std::collections::BTreeMap;

static MATERIALS: LazyLock<BTreeMap<String, String>> = LazyLock::new(|| {
    let items: Value = serde_json::from_str(include_str!("../../../../assets/items.json")).unwrap();
    items
        .as_object()
        .unwrap()
        .iter()
        .filter_map(|(k, v)| {
            Some((
                k.clone(),
                v["components"]["minecraft:repairable"]["items"]
                    .as_str()?
                    .to_owned(),
            ))
        })
        .collect()
});

fn var(bytes: &mut &[u8]) -> Option<u32> {
    let mut n = 0;
    for shift in (0..32).step_by(7) {
        let (&b, tail) = bytes.split_first()?;
        *bytes = tail;
        n |= u32::from(b & 127) << shift;
        if b < 128 {
            return Some(n);
        }
    }
    None
}
fn encode(mut n: u32, out: &mut Vec<u8>) {
    while n >= 128 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}
fn data(s: &ItemStack, id: i32) -> &[u8] {
    s.patch
        .added
        .iter()
        .find(|x| x.0 == id)
        .map_or(&[], |x| x.1.as_slice())
}
pub(super) fn entries(s: &ItemStack, id: i32) -> impl Iterator<Item = (usize, u8)> + '_ {
    let mut bytes = data(s, id);
    let count = var(&mut bytes).unwrap_or(0).min(256);
    (0..count)
        .map_while(move |_| Some((var(&mut bytes)? as usize, var(&mut bytes)? as u8)))
        .filter(|&(k, l)| k < SYNCED_REGISTRIES.enchantment.len() && l > 0)
}
fn key(id: usize) -> &'static str {
    SYNCED_REGISTRIES
        .enchantment
        .get_index(id)
        .unwrap()
        .0
        .as_str()
}
fn kind(s: &ItemStack) -> i32 {
    if s.item.id == Item::ENCHANTED_BOOK.id {
        33
    } else {
        10
    }
}
fn set(s: &mut ItemStack, id: i32, value: Vec<u8>) {
    s.patch.added.retain(|x| x.0 != id);
    s.patch.removed.retain(|&k| k != id);
    if !value.is_empty() {
        s.patch.added.push((id, value));
    }
}
fn put(s: &mut ItemStack, levels: BTreeMap<usize, u8>) {
    let id = kind(s);
    let mut bytes = vec![];
    if !levels.is_empty() {
        encode(levels.len() as u32, &mut bytes);
        for (k, l) in levels {
            encode(k as u32, &mut bytes);
            encode(l.into(), &mut bytes);
        }
        bytes.push(data(s, id).last().copied().unwrap_or(1));
    }
    set(s, id, bytes);
}
pub(crate) fn apply_command_enchantment(
    stack: &mut ItemStack,
    name: &str,
    level: u8,
) -> Result<(), &'static str> {
    let id = SYNCED_REGISTRIES
        .enchantment
        .get_index_of(name)
        .ok_or("Unknown enchantment")?;
    let rule = &RULES[name];
    if level == 0 || u64::from(level) > rule["max_level"].as_u64().unwrap_or(0) {
        return Err("Invalid enchantment level");
    }
    if !rule["supported_items"]
        .as_str()
        .is_some_and(|tag| tagged("item", tag, stack.item.registry_key))
    {
        return Err("Enchantment not supported by the held item");
    }
    let mut levels: BTreeMap<_, _> = entries(stack, 10).collect();
    if levels
        .keys()
        .any(|&k| k == id || conflict(key(k), name) || conflict(name, key(k)))
    {
        return Err("Enchantment already present or incompatible");
    }
    levels.insert(id, level);
    put(stack, levels);
    Ok(())
}

fn penalty(s: &ItemStack) -> u32 {
    var(&mut data(s, 17))
        .unwrap_or_default()
        .min(i32::MAX as u32)
}
fn prior(s: &mut ItemStack, cost: u32) {
    let mut bytes = vec![];
    if cost > 0 {
        encode(cost.min(i32::MAX as u32), &mut bytes);
    }
    set(s, 17, bytes);
}
fn increase(cost: u32) -> u32 {
    cost.saturating_mul(2).saturating_add(1)
}
pub(crate) struct Repair {
    pub item: ItemStack,
    pub levels: i16,
    pub consume: u8,
    pub refund: i32,
}
pub(crate) fn repair(
    slots: &[&mut Option<ItemStack>],
    grind: bool,
    creative: bool,
    rename: Option<Vec<u8>>,
) -> Option<Repair> {
    let first = slots[0].as_ref();
    let second = slots[1].as_ref();
    let mut item = if grind { first.or(second)? } else { first? }.clone();
    let other = if first.is_some() { second } else { None };
    let mut levels = BTreeMap::new();
    let mut work = 0u32;
    let mut consume = 0;
    let mut refund = 0;
    let mut base = penalty(&item);
    let max = durability_limit(&item).unwrap_or(0);
    if grind {
        for s in first.into_iter().chain(second) {
            if s.item_count != 1 {
                return None;
            }
            let id = kind(s);
            if durability_limit(s).is_none() && entries(s, id).next().is_none() {
                return None;
            }
            for (k, l) in entries(s, id) {
                if tagged("enchantment", "#minecraft:curse", key(k)) {
                    levels.insert(k, l);
                } else {
                    let cost = &RULES[key(k)]["min_cost"];
                    refund += cost["base"].as_i64()? as i32
                        + (l as i32 - 1) * cost["per_level_above_first"].as_i64()? as i32;
                }
            }
        }
        if let Some(rhs) = other {
            if rhs.item.id != item.item.id || (max == 0 && rhs != &item) {
                return None;
            }
            if max > 0 {
                let damage = get_item_damage(&item)
                    .saturating_add(get_item_damage(rhs))
                    .saturating_sub(max + max / 20);
                set_item_damage(&mut item, damage);
            }
        } else if entries(&item, kind(&item)).next().is_none() {
            return None;
        }
        consume = u8::from(second.is_some());
        prior(&mut item, (0..levels.len()).fold(0, |n, _| increase(n)));
        let book = kind(&item) == 33 && levels.is_empty();
        put(&mut item, levels);
        if book {
            item.item = Item::BOOK;
        }
        // Only a durability repair merges two inputs into one item.
        if other.is_some() && max == 0 {
            if item.item.components.max_stack_size < 2 {
                return None;
            }
            item.item_count = 2;
        }
    } else {
        if let Some(rhs) = other {
            if rhs.item_count == 0 {
                return None;
            }
            if max > 0
                && MATERIALS
                    .get(item.item.registry_key)
                    .is_some_and(|tag| tagged("item", tag, rhs.item.registry_key))
            {
                let mut damage = get_item_damage(&item);
                if max < 4 {
                    return None;
                }
                while damage > 0 && consume < rhs.item_count {
                    damage = damage.saturating_sub(max / 4);
                    consume += 1;
                    work += 1;
                }
                if consume > 0 {
                    set_item_damage(&mut item, damage);
                }
            } else {
                let book = kind(rhs) == 33;
                if !book {
                    if max == 0 || rhs.item.id != item.item.id {
                        return None;
                    }
                    let damage = get_item_damage(&item);
                    let next = damage
                        .saturating_sub(max.saturating_sub(get_item_damage(rhs)) + max * 12 / 100);
                    if next < damage {
                        set_item_damage(&mut item, next);
                        work += 2;
                    }
                }
                consume = 1;
                levels.extend(entries(&item, kind(&item)));
                let mut accepted = false;
                let mut rejected = false;
                for (k, l) in entries(rhs, kind(rhs)) {
                    let name = key(k);
                    let rule = &RULES[name];
                    let mut valid = creative
                        || kind(&item) == 33
                        || tagged(
                            "item",
                            rule["supported_items"].as_str()?,
                            item.item.registry_key,
                        );
                    for &old in levels.keys() {
                        if old != k && (conflict(key(old), name) || conflict(name, key(old))) {
                            valid = false;
                            work += 1;
                        }
                    }
                    if !valid {
                        rejected = true;
                        continue;
                    }
                    accepted = true;
                    let old = levels.get(&k).copied().unwrap_or_default();
                    let new = if old == l {
                        l.saturating_add(1)
                    } else {
                        old.max(l)
                    }
                    .min(rule["max_level"].as_u64()? as u8);
                    levels.insert(k, new);
                    let price = rule["anvil_cost"].as_u64()? as u32;
                    work += u32::from(new) * if book { (price / 2).max(1) } else { price };
                    if item.item_count > 1 {
                        work = work.max(40);
                    }
                }
                if rejected && !accepted {
                    return None;
                }
                if accepted {
                    put(&mut item, levels);
                }
            }
            if work > 0 {
                let right_cost = penalty(rhs);
                prior(&mut item, increase(base.max(right_cost)));
                base = base.saturating_add(right_cost);
            } else {
                // A rename alone must neither charge for nor consume the second input.
                consume = 0;
            }
        }
        let rename_only = work == 0;
        if let Some(bytes) = rename
            && data(&item, 5) != bytes
        {
            set(&mut item, 5, bytes);
            work += 1;
        }
        if work == 0 {
            return None;
        }
        work = work
            .saturating_add(base)
            .min(if rename_only { 39 } else { 32767 });
    }
    Some(Repair {
        item,
        levels: work as i16,
        consume,
        refund,
    })
}
pub(crate) fn fishing_loot(mut s: ItemStack) -> ItemStack {
    if matches!(s.item.registry_key, "book" | "bow" | "fishing_rod") {
        let result = roll(s.item.registry_key, 30, rand::random(), true);
        if !result.is_empty() {
            if s.item.id == Item::BOOK.id {
                s.item = Item::ENCHANTED_BOOK;
            }
            put(
                &mut s,
                result.into_iter().map(|(i, l)| (i as usize, l)).collect(),
            );
        }
        if let Some(max) = durability_limit(&s) {
            set_item_damage(&mut s, rand::thread_rng().gen_range(3 * max / 4..max));
        }
    }
    s
}
pub(crate) fn librarian_book(
    seed: u64,
    regional: Option<(&str, Option<u8>)>,
) -> (ItemStack, ItemStack) {
    let mut rng = StdRng::seed_from_u64(seed);
    let keys = super::TAGS["enchantment"]["minecraft:tradeable"]
        .as_array()
        .unwrap();
    let (name, fixed) =
        regional.unwrap_or_else(|| (keys[rng.gen_range(0..keys.len())].as_str().unwrap(), None));
    let id = SYNCED_REGISTRIES.enchantment.get_index_of(name).unwrap();
    let level = fixed
        .unwrap_or_else(|| rng.gen_range(1..=RULES[name]["max_level"].as_u64().unwrap() as u8));
    let mut price = 2 + 3 * level + rng.gen_range(0..5 + 10 * level);
    if tagged("enchantment", "#minecraft:double_trade_price", name) {
        price *= 2;
    }
    let mut s = ItemStack::new(1, Item::ENCHANTED_BOOK);
    put(&mut s, BTreeMap::from([(id, level)]));
    (ItemStack::new(price.min(64), Item::EMERALD), s)
}

pub(crate) fn trade_equipment(stack: &mut ItemStack, power: u8, seed: u64) {
    let entries = super::roll_from(
        stack.item.registry_key,
        i32::from(power),
        seed,
        "#minecraft:on_traded_equipment",
    );
    put(
        stack,
        entries
            .into_iter()
            .map(|(k, l)| (usize::from(k), l))
            .collect(),
    );
}

pub(crate) fn mob_equipment(stack: &mut ItemStack, power: u8, seed: u64) {
    let entries = roll(stack.item.registry_key, i32::from(power), seed, false);
    if !entries.is_empty() {
        put(
            stack,
            entries
                .into_iter()
                .map(|(k, l)| (usize::from(k), l))
                .collect(),
        );
    }
}
