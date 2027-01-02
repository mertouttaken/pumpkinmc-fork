use super::player::Player;
use crate::server::Server;
use pumpkin_data::item::Item;
use pumpkin_protocol::client::play::CSetContainerProperty;
use pumpkin_util::{GameMode, math::position::BlockPos};
use pumpkin_world::item::ItemStack;
use rand::{Rng, SeedableRng, rngs::StdRng};
use serde_json::Value;
use std::sync::{LazyLock, atomic::Ordering::Relaxed};

static RULES: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str::<Value>(include_str!("../../../assets/synced_registries.json")).unwrap()["enchantment"].take()
});
static TAGS: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../../assets/tags.json")).unwrap());
static ENCHANTABILITY: LazyLock<std::collections::HashMap<String, i32>> = LazyLock::new(|| {
    let items: Value = serde_json::from_str(include_str!("../../../assets/items.json")).unwrap();
    items
        .as_object()
        .unwrap()
        .iter()
        .filter_map(|(k, v)| {
            Some((
                k.clone(),
                v["components"]["minecraft:enchantable"]["value"].as_i64()? as i32,
            ))
        })
        .collect()
});

mod repair;
pub(crate) use repair::{
    apply_command_enchantment, fishing_loot, librarian_book, mob_equipment, repair, trade_equipment,
};

pub fn level(stack: &ItemStack, name: &str) -> u8 {
    let Some(id) = pumpkin_registry::SYNCED_REGISTRIES
        .enchantment
        .get_index_of(name)
    else {
        return 0;
    };
    repair::entries(stack, 10)
        .find(|&(key, _)| key == id)
        .map_or(0, |(_, lvl)| lvl.min(10))
}

pub fn sensitive(entity: &str, enchant: &str) -> bool {
    tagged(
        "entity_type",
        &format!("#minecraft:sensitive_to_{enchant}"),
        entity.trim_start_matches("minecraft:"),
    )
}

pub(super) fn impaling_bonus(entity: &str, level: u8) -> f32 {
    if level > 0 && sensitive(entity, "impaling") {
        2.5 * f32::from(level)
    } else {
        0.
    }
}

fn conflict(a: &str, b: &str) -> bool {
    RULES[a]["exclusive_set"]
        .as_str()
        .is_some_and(|tag| tagged("enchantment", tag, b))
}

fn tagged(reg: &str, tag: &str, key: &str) -> bool {
    if let Some(tag) = tag.strip_prefix('#') {
        TAGS[reg][tag]
            .as_array()
            .is_some_and(|list| list.iter().any(|v| v == key))
    } else {
        tag.trim_start_matches("minecraft:") == key
    }
}

fn roll(stack: &ItemStack, cost: i32, seed: u64, treasure: bool) -> Vec<(u8, u8)> {
    roll_from(
        stack,
        cost,
        seed,
        if treasure {
            "#minecraft:on_random_loot"
        } else {
            "#minecraft:in_enchanting_table"
        },
    )
}
fn roll_from(stack: &ItemStack, cost: i32, seed: u64, pool: &str) -> Vec<(u8, u8)> {
    let mut rng = StdRng::seed_from_u64(seed);
    let name = stack.item.registry_key;
    let book = name == "book";
    let value =
        super::components::enchantability(stack, ENCHANTABILITY.get(name).copied().unwrap_or(0));
    if value == 0 && (!book || stack.patch.removed.contains(&27)) {
        return vec![];
    }
    let base = cost + 1 + rng.gen_range(0..=value / 4) + rng.gen_range(0..=value / 4);
    let mut power = ((base as f32 * (1.0 + (rng.r#gen::<f32>() + rng.r#gen::<f32>() - 1.) * 0.15))
        .round() as i32)
        .max(1);
    let mut choices = Vec::new();
    for (id, (key, _)) in pumpkin_registry::SYNCED_REGISTRIES
        .enchantment
        .iter()
        .enumerate()
    {
        let rule = &RULES[key];
        if !tagged("enchantment", pool, key) {
            continue;
        }
        let target = rule["primary_items"]
            .as_str()
            .or(rule["supported_items"].as_str())
            .unwrap_or("");
        if !book && !tagged("item", target, name) {
            continue;
        }
        let cost_at = |kind: &str, l: i32| {
            rule[kind]["base"].as_i64().unwrap_or(0) as i32
                + (l - 1) * rule[kind]["per_level_above_first"].as_i64().unwrap_or(0) as i32
        };
        for l in (1..=rule["max_level"].as_i64().unwrap_or(1) as i32).rev() {
            if (cost_at("min_cost", l)..=cost_at("max_cost", l)).contains(&power) {
                choices.push((
                    id as u8,
                    l as u8,
                    key.as_str(),
                    rule["weight"].as_u64().unwrap_or(1),
                ));
                break;
            }
        }
    }
    let mut selected = vec![];
    while !choices.is_empty() {
        let mut pick = rng.gen_range(0..choices.iter().map(|c| c.3).sum::<u64>());
        let &(id, l, key, _) = choices
            .iter()
            .find(|c| {
                if pick < c.3 {
                    true
                } else {
                    pick -= c.3;
                    false
                }
            })
            .unwrap();
        selected.push((id, l));
        if rng.gen_range(0..50) > power {
            break;
        }
        choices.retain(|c| c.0 != id && !conflict(key, c.2) && !conflict(c.2, key));
        power /= 2;
    }
    if book && pool == "#minecraft:in_enchanting_table" && selected.len() > 1 {
        selected.remove(rng.gen_range(0..selected.len()));
    }
    selected
}

impl Player {
    pub async fn enchant_menu(&self, _server: &Server, action: Option<(i32, i32)>) {
        let Some(id) = self.open_container.load() else {
            return;
        };
        let (pos, view) = {
            let menu_world = self.world().await;
            let views = menu_world.open_containers.read().await;
            let Some(v) = views.get(&id) else {
                return;
            };
            if !v.get_block().is_some_and(|b| b.name == "enchanting_table") {
                return;
            }
            let (Some(pos), Some(view)) = (v.get_location(), v.try_open(self.entity_id())) else {
                return;
            };
            (pos, view.clone())
        };
        let world = self.world().await;
        if !self.can_interact_with_block_at(&pos, 1.)
            || !world
                .get_block(&pos)
                .await
                .is_ok_and(|b| b.name == "enchanting_table")
        {
            return;
        }
        let window = self.inventory.lock().await.total_opened_containers;
        let mut shelves = 0;
        for x in -2i32..=2 {
            for z in -2i32..=2 {
                if x.abs().max(z.abs()) != 2 {
                    continue;
                }
                for y in 0..=1 {
                    let at = |x, z| BlockPos::new(pos.0.x + x, pos.0.y + y, pos.0.z + z);
                    if world
                        .get_block(&at(x, z))
                        .await
                        .is_ok_and(|b| b.name == "bookshelf")
                        && world
                            .get_block_state(&at(x / 2, z / 2))
                            .await
                            .is_ok_and(|s| s.air)
                    {
                        shelves += 1;
                    }
                }
            }
        }
        shelves = shelves.min(15);
        let mut menu = view.lock().await;
        let slots = menu.all_slots();
        let seed = self.enchant_seed.load(Relaxed);
        let mut rng = StdRng::seed_from_u64(seed as u64);
        let mut props = [0, 0, 0, (seed & !15) as i16, -1, -1, -1, -1, -1, -1];
        let mut spend = 0;
        let mut enchanted = false;
        if let Some(stack) = slots[0].as_ref()
            && stack.item_count == 1
            && !stack
                .patch
                .added
                .iter()
                .any(|(id, _)| matches!(id, 10 | 33))
        {
            let name = stack.item.registry_key;
            for i in 0..3usize {
                let base = rng.gen_range(1..=8) + shelves / 2 + rng.gen_range(0..=shelves);
                let cost = match i {
                    0 => (base / 3).max(1),
                    1 => base * 2 / 3 + 1,
                    _ => base.max(shelves * 2),
                };
                if cost <= i as i32 {
                    continue;
                }
                let result = roll(stack, cost, seed.wrapping_add(i as i32) as u64, false);
                let Some(&(preview, lvl)) = result.first() else {
                    continue;
                };
                props[i] = cost as i16;
                props[i + 4] = preview.into();
                props[i + 7] = lvl.into();
                if action != Some((window, i as i32)) || self.gamemode.load() == GameMode::Spectator
                {
                    continue;
                }
                let creative = self.gamemode.load() == GameMode::Creative;
                if !creative
                    && (self.experience_level.load(Relaxed) < cost
                        || !slots[1].as_ref().is_some_and(|s| {
                            s.item.id == Item::LAPIS_LAZULI.id && s.item_count > i as u8
                        }))
                {
                    continue;
                }
                let mut out = stack.clone();
                let mut bytes = vec![result.len() as u8];
                for (id, l) in result {
                    bytes.extend([id, l]);
                }
                bytes.push(1);
                if name == "book" {
                    out.item = Item::ENCHANTED_BOOK;
                }
                let kind = if name == "book" { 33 } else { 10 };
                out.patch.removed.retain(|k| *k != kind);
                out.patch.added.push((kind, bytes));
                *slots[0] = Some(out);
                enchanted = true;
                if !creative {
                    spend = i as i32 + 1;
                    if let Some(lapis) = slots[1].as_mut() {
                        lapis.item_count -= spend as u8;
                        if lapis.item_count == 0 {
                            *slots[1] = None;
                        }
                    }
                }
                let new_seed = rand::random::<i32>();
                self.enchant_seed.store(new_seed, Relaxed);
                props = [0, 0, 0, (new_seed & !15) as i16, -1, -1, -1, -1, -1, -1];
                break;
            }
        }
        drop(slots);
        if action.is_some() {
            self.set_container_content(Some(&mut *menu)).await;
        }
        drop(menu);
        if enchanted {
            self.grant_advancement("minecraft:story/enchant_item", "enchanted")
                .await;
        }
        if spend > 0 {
            self.add_experience_levels(-spend).await;
        }
        for (key, value) in props.into_iter().enumerate() {
            self.client
                .enqueue_packet(&CSetContainerProperty::new(
                    window.into(),
                    key as i16,
                    value,
                ))
                .await;
        }
    }
}
