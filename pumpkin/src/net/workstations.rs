use std::sync::LazyLock;

use pumpkin_data::item::Item;
use pumpkin_inventory::Container;
use pumpkin_protocol::codec::slot::Slot;
use pumpkin_world::item::ItemStack;

static TRIM_REGISTRY: LazyLock<(Vec<String>, Vec<String>)> = LazyLock::new(|| {
    let registry: serde_json::Value =
        serde_json::from_str(include_str!("../../../assets/synced_registries.json"))
            .expect("synced_registries.json");
    let patterns = registry["trim_pattern"]
        .as_object()
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    let materials = registry["trim_material"]
        .as_object()
        .map(|m| {
            m.values()
                .map(|v| {
                    v["ingredient"]
                        .as_str()
                        .unwrap_or("")
                        .trim_start_matches("minecraft:")
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default();
    (patterns, materials)
});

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
            let (patterns, materials) = &*TRIM_REGISTRY;
            let mat = materials
                .iter()
                .position(|ing| ing == last.item.registry_key)?;
            let style = patterns.iter().position(|k| k == pattern)?;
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
                // Protocol 769 MapPostProcessing: 0 = LOCK, 1 = SCALE.
                out.patch
                    .added
                    .push((38, vec![u8::from(second.item.registry_key == "paper")]));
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
pub fn bundle_top(stack: &ItemStack) -> Option<ItemStack> {
    if !is_bundle(stack) {
        return None;
    }
    let (_, raw) = stack.patch.added.iter().find(|v| v.0 == 40)?;
    let (&n, rest) = raw.split_first()?;
    if n == 0 {
        return None;
    }
    let mut decoder = pumpkin_protocol::ser::deserializer::Deserializer::new(rest);
    use serde::Deserialize;
    Slot::deserialize(&mut decoder)
        .ok()
        .and_then(|s| s.to_stack().ok())
        .flatten()
}

pub fn bundle(
    cursor: &mut Option<ItemStack>,
    slot: &mut Option<ItemStack>,
    target_limit: Option<u8>,
) -> bool {
    let from_cursor = cursor.as_ref().is_some_and(is_bundle);
    let (bag, other) = if from_cursor {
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
        if from_cursor {
            let limit = target_limit.unwrap_or(0);
            if limit == 0 {
                return true;
            }
            if items[0].item_count <= limit {
                *other = Some(items.remove(0));
            } else {
                let mut moved = items[0].clone();
                moved.item_count = limit;
                items[0].item_count -= limit;
                *other = Some(moved);
            }
        } else {
            *other = Some(items.remove(0));
        }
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

pub(crate) fn unpack(s: &ItemStack, id: i32, limit: u8) -> Option<Vec<Option<ItemStack>>> {
    use serde::Deserialize;
    let raw = &s.patch.added.iter().find(|p| p.0 == id)?.1;
    let (&count, rest) = raw.split_first()?;
    if count > limit {
        return None;
    }
    let mut d = pumpkin_protocol::ser::deserializer::Deserializer::new(rest);
    (0..count)
        .map(|_| Slot::deserialize(&mut d).ok()?.to_stack().ok())
        .collect()
}
pub(crate) fn pack(s: &mut ItemStack, id: i32, slots: &[Option<ItemStack>]) {
    use serde::Serialize;
    s.patch.added.retain(|v| v.0 != id);
    s.patch.removed.retain(|v| *v != id);
    let Some(end) = slots.iter().rposition(Option::is_some) else {
        return;
    };
    let mut bytes = vec![(end + 1) as u8];
    for item in &slots[..=end] {
        Slot::from(item.as_ref())
            .serialize(&mut pumpkin_protocol::ser::serializer::Serializer::new(
                &mut bytes,
            ))
            .expect("in-memory slot");
    }
    s.patch.added.push((id, bytes));
}
impl crate::entity::player::Player {
    pub async fn empty_bundle_slot(&self, slot: usize, mut bag: ItemStack) {
        let Some(mut items) = unpack(&bag, 40, 64) else {
            return;
        };
        if items.is_empty() {
            return;
        }
        let Some(top) = items.remove(0) else {
            return;
        };
        let mut inv = self.inventory.lock().await;
        if inv.get_slot(slot).ok().and_then(|s| s.as_ref()) != Some(&bag) {
            return;
        }
        let original_bag = bag.clone();
        pack(&mut bag, 40, &items);
        self.update_single_slot(&mut inv, slot, bag.clone()).await;
        drop(inv);
        let w = self.world().await;
        let e = &self.living_entity.entity;
        let yaw = f64::from(e.yaw.load()).to_radians();
        let pos = self
            .position()
            .add_raw(-yaw.sin() * 0.6, 1.2, yaw.cos() * 0.6);
        let item = std::sync::Arc::new(
            crate::entity::item::ItemEntity::from_stack(
                w.create_entity(pos, pumpkin_data::entity::EntityType::ITEM),
                top.clone(),
            )
            .await,
        );
        crate::entity::EntityBase::get_entity(&*item)
            .velocity
            .store(pumpkin_util::math::vector3::Vector3::new(
                -yaw.sin() * 0.22,
                0.1,
                yaw.cos() * 0.22,
            ));
        if w.spawn_entity(item.clone()).await {
            item.send_meta_packet().await;
        } else {
            // Chunk item cap rejected the drop; restore the bundle or return the item safely.
            let mut inv = self.inventory.lock().await;
            if inv.get_slot(slot).ok().and_then(|s| s.as_ref()) == Some(&bag) {
                self.update_single_slot(&mut inv, slot, original_bag).await;
            } else {
                drop(inv);
                self.return_stack(top).await;
            }
        }
    }
}
