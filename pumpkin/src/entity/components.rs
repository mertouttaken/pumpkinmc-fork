//! Decode only the supported Java 769 component payloads. Explicit removals
//! suppress item defaults, including defaults from the item registry.
use pumpkin_world::item::{ComponentPatch, ItemStack};

pub(crate) fn resolve<'a, T>(
    patch: &'a ComponentPatch,
    id: i32,
    base: Option<T>,
    decode: impl FnOnce(&'a [u8]) -> Option<T>,
) -> Option<T> {
    if patch.removed.contains(&id) {
        return None;
    }
    match patch.added.iter().find(|(k, _)| *k == id) {
        Some((_, bytes)) => decode(bytes),
        None => base,
    }
}
fn number(input: &mut &[u8]) -> Option<u32> {
    let mut out = 0;
    for shift in (0..=28).step_by(7) {
        let (&b, rest) = input.split_first()?;
        if shift == 28 && b > 7 {
            return None;
        }
        *input = rest;
        out |= u32::from(b & 127) << shift;
        if b < 128 {
            return Some(out);
        }
    }
    None
}
fn float(input: &mut &[u8]) -> Option<f32> {
    let (head, tail) = input.split_at_checked(4)?;
    *input = tail;
    let v = f32::from_be_bytes(head.try_into().ok()?);
    v.is_finite().then_some(v)
}
fn identifier<'a>(input: &mut &'a [u8]) -> Option<&'a str> {
    let n = number(input)? as usize;
    if n == 0 || n > 32767 {
        return None;
    }
    let (head, tail) = input.split_at_checked(n)?;
    *input = tail;
    let key = std::str::from_utf8(head).ok()?;
    let (ns, path) = key.split_once(':').unwrap_or(("minecraft", key));
    let valid = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-".contains(&b);
    if ns.is_empty()
        || path.is_empty()
        || !ns.bytes().all(valid)
        || !path.bytes().all(|b| valid(b) || b == b'/')
    {
        return None;
    }
    Some(key.strip_prefix("minecraft:").unwrap_or(key))
}

pub(crate) fn food(
    stack: &ItemStack,
    base: Option<(u32, f32, bool, u8)>,
) -> Option<(u32, f32, bool, u8)> {
    // Milk and potions use the consumption animation without a food component.
    if stack.patch.removed.contains(&22) {
        return None;
    }
    if matches!(
        stack.item.registry_key,
        "milk_bucket" | "potion" | "ominous_bottle"
    ) && stack.patch.removed.contains(&21)
    {
        return base;
    }
    resolve(&stack.patch, 21, base, |mut bytes| {
        let value = number(&mut bytes)?;
        let sat = float(&mut bytes)?;
        if sat < 0. || !matches!(bytes, [0] | [1]) {
            return None;
        }
        Some((
            value.min(20),
            sat.min(20.),
            bytes[0] != 0,
            base.map_or(32, |v| v.3),
        ))
    })
}

pub(crate) fn cooldown(stack: &ItemStack, default: i32) -> Option<(&str, i32)> {
    let name = stack.item.registry_key;
    resolve(
        &stack.patch,
        24,
        (default > 0).then_some((name, default)),
        |mut bytes| {
            let seconds = float(&mut bytes)?;
            if seconds <= 0. {
                return None;
            }
            let key = match bytes {
                [0] => name,
                [1, rest @ ..] => {
                    let mut group = rest;
                    let key = identifier(&mut group)?;
                    if !group.is_empty() {
                        return None;
                    }
                    key
                }
                _ => return None,
            };
            Some((key, ((seconds * 20.) as i32).max(1)))
        },
    )
}
pub(crate) fn enchantability(stack: &ItemStack, base: i32) -> i32 {
    resolve(&stack.patch, 27, Some(base), |mut bytes| {
        let v = number(&mut bytes)?;
        bytes.is_empty().then_some(v.min(65535) as i32)
    })
    .unwrap_or(0)
}
pub(crate) fn song(stack: &ItemStack) -> Option<usize> {
    let songs = &pumpkin_registry::SYNCED_REGISTRIES.jukebox_song;
    let index = |key: &str| songs.get_index_of(key.strip_prefix("minecraft:").unwrap_or(key));
    let base = stack
        .item
        .components
        .jukebox_playable
        .as_ref()
        .and_then(|p| index(&p.song));
    resolve(&stack.patch, 52, base, |bytes| {
        let (&holder, mut rest) = bytes.split_first()?;
        let id = match holder {
            0 => index(identifier(&mut rest)?)?,
            1 => number(&mut rest)?.checked_sub(1)? as usize,
            _ => return None,
        };
        (id < songs.len() && matches!(rest, [0] | [1])).then_some(id)
    })
}
pub(crate) fn resists(
    patch: &ComponentPatch,
    base: bool,
    kind: pumpkin_data::damage::DamageType,
) -> bool {
    use pumpkin_data::{
        damage::DamageType,
        tag::{RegistryKey, get_tag_values},
    };
    resolve(patch, 25, Some(base), |mut bytes| {
        let key = identifier(&mut bytes)?;
        if !bytes.is_empty() || key.contains(':') {
            return None;
        }
        Some(
            get_tag_values(RegistryKey::DamageType, &format!("minecraft:{key}"))?
                .iter()
                .any(|name| DamageType::from_name(name) == Some(kind)),
        )
    })
    .unwrap_or(false)
}

impl super::player::Player {
    pub(crate) async fn debug_property(
        &self,
        world: &std::sync::Arc<crate::world::World>,
        pos: pumpkin_util::math::position::BlockPos,
        block: &pumpkin_data::block::Block,
        id: u16,
        slot: usize,
        stack: &ItemStack,
        select: bool,
    ) {
        use pumpkin_nbt::{Nbt, compound::NbtCompound, deserializer::NbtReadHelper};
        use pumpkin_util::{GameMode, PermissionLvl, text::TextComponent};
        if self.gamemode.load() != GameMode::Creative
            || self.permission_lvl.load() < PermissionLvl::Two
            || stack.patch.removed.contains(&46)
        {
            return;
        }
        let props = block.property_layout();
        if props.is_empty() {
            return;
        }
        let mut data = if let Some((_, raw)) = stack.patch.added.iter().find(|(k, _)| *k == 46) {
            if raw.len() > 65536 {
                return;
            }
            let mut input = raw.as_slice();
            let Ok(nbt) = Nbt::read_unnamed(&mut NbtReadHelper::new(&mut input)) else {
                return;
            };
            if !input.is_empty()
                || nbt
                    .root_tag
                    .child_tags
                    .iter()
                    .any(|(_, v)| v.extract_string().is_none())
            {
                return;
            }
            nbt.root_tag
        } else {
            NbtCompound::new()
        };
        let key = format!("minecraft:{}", block.name);
        let selected = data
            .get_string(&key)
            .or_else(|| data.get_string(block.name))
            .and_then(|v| props.iter().position(|(name, _, _)| *name == v.as_str()));
        let reverse = self
            .living_entity
            .entity
            .sneaking
            .load(std::sync::atomic::Ordering::Relaxed);
        let cycle = |index: usize, n: usize| {
            if reverse {
                (index + n - 1) % n
            } else {
                (index + 1) % n
            }
        };
        let index = if select {
            selected.map_or(if reverse { props.len() - 1 } else { 0 }, |i| {
                cycle(i, props.len())
            })
        } else {
            selected.unwrap_or(0)
        };
        let (name, _, values) = props[index];
        let Some(value) = block.property_value(id, name) else {
            return;
        };
        let shown = if select {
            data.child_tags
                .retain(|(k, _)| k != &key && k != block.name);
            data.put_string(&key, name.to_owned());
            let encoded = Nbt::new(String::new(), data).write_unnamed().to_vec();
            if encoded.len() > 65536 {
                return;
            }
            let mut inv = self.inventory.lock().await;
            if inv.get_selected_slot() != slot {
                return;
            }
            let Ok(Some(held)) = inv.get_slot(slot) else {
                return;
            };
            if held != stack {
                return;
            }
            held.patch.added.retain(|(k, _)| *k != 46);
            held.patch.added.push((46, encoded));
            inv.increment_state_id();
            self.sync_inventory_slot(&mut inv, slot).await;
            value
        } else {
            let Some(i) = values.iter().position(|v| *v == value) else {
                return;
            };
            let next = values[cycle(i, values.len())];
            let Some(new_id) = block.with_property_values(id, &[(name, next)]) else {
                return;
            };
            if !world
                .replace_block_state(&pos, id, new_id, crate::world::BlockFlags::NOTIFY_ALL)
                .await
            {
                return;
            }
            next
        };
        self.send_system_message_raw(&TextComponent::text(format!("{name} = {shown}")), true)
            .await;
    }
}
