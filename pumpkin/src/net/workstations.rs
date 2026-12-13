use pumpkin_data::item::Item;
use pumpkin_inventory::Container;
use pumpkin_protocol::codec::slot::Slot;
use pumpkin_world::item::ItemStack;

pub fn output(slots: &[&mut Option<ItemStack>]) -> Option<ItemStack> {
    let first = slots[0].as_ref()?;
    let second = slots[1].as_ref()?;
    let mut out = second.clone();
    out.item_count = 1;
    if slots.len() == 4 {
        let last = slots[2].as_ref()?;
        if first.item.id == Item::NETHERITE_UPGRADE_SMITHING_TEMPLATE.id
            && last.item.id == Item::NETHERITE_INGOT.id
        {
            let base = second.item.registry_key.strip_prefix("diamond_")?;
            if !matches!(
                base,
                "sword"
                    | "axe"
                    | "shovel"
                    | "hoe"
                    | "pickaxe"
                    | "helmet"
                    | "chestplate"
                    | "leggings"
                    | "boots"
            ) {
                return None;
            }
            out.item = Item::from_registry_key(&format!("netherite_{base}"))?;
        } else {
            let pattern = first
                .item
                .registry_key
                .strip_suffix("_armor_trim_smithing_template")?;
            if !["helmet", "chestplate", "leggings", "boots"]
                .iter()
                .any(|kind| second.item.registry_key.ends_with(kind))
            {
                return None;
            }
            let registry: serde_json::Value =
                serde_json::from_str(include_str!("../../../assets/synced_registries.json"))
                    .ok()?;
            let patterns = registry["trim_pattern"].as_object()?;
            let materials = registry["trim_material"].as_object()?;
            let mat = materials.values().position(|v| {
                v["ingredient"]
                    .as_str()
                    .is_some_and(|s| s.trim_start_matches("minecraft:") == last.item.registry_key)
            })?;
            let style = patterns.keys().position(|k| k == pattern)?;
            out.patch.added.retain(|(id, _)| *id != 45);
            out.patch
                .added
                .push((45, vec![mat as u8 + 1, style as u8 + 1, 1]));
        }
    } else {
        if first.item.id != Item::FILLED_MAP.id {
            return None;
        }
        out = first.clone();
        match second.item.registry_key {
            "map" => out.item_count = 2,
            "paper" | "glass_pane" => {
                out.item_count = 1;
                out.patch.added.retain(|(id, _)| *id != 38);
                out.patch
                    .added
                    .push((38, vec![u8::from(second.item.registry_key == "glass_pane")]));
            }
            _ => return None,
        }
    }
    Some(out)
}
pub fn refresh(menu: &mut dyn Container) {
    let mut slots = menu.all_slots();
    let result = output(&slots);
    **slots.last_mut().unwrap() = result;
}

fn is_bundle(stack: &ItemStack) -> bool {
    stack.item.registry_key.ends_with("bundle")
}
fn weight(stack: &ItemStack) -> usize {
    64 / usize::from(stack.item.components.max_stack_size.max(1))
}
pub fn bundle(cursor: &mut Option<ItemStack>, slot: &mut Option<ItemStack>) -> bool {
    let (bag, other) = if cursor.as_ref().is_some_and(is_bundle) {
        (cursor.as_mut().unwrap(), slot)
    } else if slot.as_ref().is_some_and(is_bundle) {
        (slot.as_mut().unwrap(), cursor)
    } else {
        return false;
    };
    let mut items = Vec::new();
    if let Some((_, raw)) = bag.patch.added.iter().find(|v| v.0 == 40) {
        let Some((&n, rest)) = raw.split_first() else {
            return true;
        };
        let mut decoder = pumpkin_protocol::ser::deserializer::Deserializer::new(rest);
        for _ in 0..n {
            use serde::Deserialize;
            let Some(stack) = Slot::deserialize(&mut decoder)
                .ok()
                .and_then(|s| s.to_stack().ok())
                .flatten()
            else {
                return true;
            };
            items.push(stack);
        }
    }
    if let Some(stack) = other {
        if is_bundle(stack) || stack.item.registry_key.ends_with("shulker_box") {
            return true;
        }
        let used: usize = items
            .iter()
            .map(|s| weight(s) * usize::from(s.item_count))
            .sum();
        let n = usize::from(stack.item_count)
            .min(64usize.saturating_sub(used) / weight(stack).max(1)) as u8;
        if n == 0 {
            return true;
        }
        let mut moved = stack.clone();
        moved.item_count = n;
        items.insert(0, moved);
        stack.item_count -= n;
        if stack.item_count == 0 {
            *other = None;
        }
    } else if !items.is_empty() {
        *other = Some(items.remove(0));
    }
    let mut bytes = vec![items.len() as u8];
    for s in items {
        use serde::Serialize;
        Slot::from(&s)
            .serialize(&mut pumpkin_protocol::ser::serializer::Serializer::new(
                &mut bytes,
            ))
            .expect("in-memory item");
    }
    bag.patch.added.retain(|v| v.0 != 40);
    if bytes.len() > 1 {
        bag.patch.added.push((40, bytes));
    }
    true
}
