//! Transfer block entity data while the block write still owns the removed contents.
use super::{Contents, Occupant};
use pumpkin_data::item::Item;
use pumpkin_nbt::{Nbt, compound::NbtCompound, deserializer::NbtReadHelper};
use pumpkin_world::item::ItemStack;
type Components = Vec<(i32, Vec<u8>)>;

fn put(out: &mut Vec<u8>, mut n: u32) {
    while n >= 128 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}
fn number(input: &mut &[u8]) -> Option<u32> {
    let mut n = 0;
    for shift in (0..=28).step_by(7) {
        let (&b, rest) = input.split_first()?;
        *input = rest;
        if shift == 28 && b > 7 {
            return None;
        }
        n |= u32::from(b & 127) << shift;
        if b < 128 {
            return Some(n);
        }
    }
    None
}
fn string<'a>(input: &mut &'a [u8]) -> Option<&'a str> {
    let len = number(input)? as usize;
    let value = std::str::from_utf8(input.get(..len)?).ok()?;
    *input = &input[len..];
    Some(value)
}
pub(crate) fn copy_state(out: &mut Components, props: &[(String, String)], names: &[&str]) {
    let values: Vec<_> = props
        .iter()
        .filter(|(k, _)| names.contains(&k.as_str()))
        .collect();
    if values.is_empty() {
        return;
    }
    let mut data = Vec::new();
    put(&mut data, values.len() as u32);
    for (k, v) in values {
        for s in [k, v] {
            put(&mut data, s.len() as u32);
            data.extend_from_slice(s.as_bytes());
        }
    }
    out.push((63, data));
}
fn component(name: &str) -> Option<i32> {
    Some(match name.trim_start_matches("minecraft:") {
        "custom_name" => 5,
        "item_name" => 6,
        "rarity" => 9,
        "hide_additional_tooltip" => 15,
        "profile" => 57,
        "note_block_sound" => 58,
        "banner_patterns" => 59,
        "pot_decorations" => 61,
        "bees" => 64,
        "lock" => 65,
        "container_loot" => 66,
        _ => return None,
    })
}
pub(crate) fn copy_components(out: &mut Components, source: &[(i32, Vec<u8>)], names: &[&str]) {
    for id in names.iter().filter_map(|s| component(s)) {
        if let Some(value) = source.iter().find(|(k, _)| *k == id)
            && !out.iter().any(|(k, _)| *k == id)
        {
            out.push(value.clone());
        }
    }
}
pub(crate) fn sherds(parts: &[(i32, Vec<u8>)]) -> Vec<Item> {
    let mut out = Vec::new();
    if let Some((_, data)) = parts.iter().find(|(k, _)| *k == 61) {
        let mut bytes = data.as_slice();
        for _ in 0..number(&mut bytes).unwrap_or(0).min(4) {
            let item = number(&mut bytes)
                .and_then(|n| u16::try_from(n).ok())
                .and_then(Item::from_id)
                .filter(|s| s.registry_key.ends_with("_pottery_sherd"))
                .unwrap_or(Item::BRICK);
            out.push(item);
        }
    }
    out.resize(4, Item::BRICK);
    out
}

impl Occupant {
    pub(super) fn from_tag(tag: NbtCompound, elapsed: u32, min: u32) -> Option<Self> {
        if tag
            .get_string("id")
            .is_some_and(|id| !matches!(id.as_str(), "bee" | "minecraft:bee"))
        {
            return None;
        }
        let health = tag.get_float("Health").unwrap_or(10.);
        if !health.is_finite() || health <= 0. {
            return None;
        }
        Some(Self {
            uuid: uuid::Uuid::new_v4().to_string(),
            health,
            age: tag.get_int("Age").unwrap_or(0),
            nectar: tag.get_bool("HasNectar").unwrap_or(false),
            elapsed,
            remaining: min.saturating_sub(elapsed),
            data: Nbt::new(String::new(), tag).write_unnamed().to_vec(),
        })
    }
    pub(super) fn tag(&self) -> NbtCompound {
        let mut tag = Nbt::read_unnamed(&mut NbtReadHelper::new(self.data.as_slice()))
            .map(|n| n.root_tag)
            .unwrap_or_default();
        tag.child_tags
            .retain(|(k, _)| !matches!(k.as_str(), "Health" | "Age" | "HasNectar" | "id"));
        tag.put_string("id", "minecraft:bee".into());
        tag.put_float("Health", self.health);
        tag.put_int("Age", self.age);
        tag.put_bool("HasNectar", self.nectar);
        tag
    }
}
pub(crate) fn bees_from_nbt(tags: &[pumpkin_nbt::tag::NbtTag]) -> Option<Vec<u8>> {
    // Only new entries use the live capacity. Never invalidate a previously packed hive.
    let max_bees = 16;
    if tags.len() > max_bees {
        return None;
    }
    let mut out = vec![tags.len() as u8];
    for t in tags {
        let bee = t.extract_compound()?;
        let entity = bee.get_compound("entity_data")?;
        let data = Nbt::new(String::new(), entity.clone()).write_unnamed();
        if data.len() > 65536 {
            return None;
        }
        out.extend_from_slice(&data);
        for k in ["ticks_in_hive", "min_ticks_in_hive"] {
            put(&mut out, bee.get_int(k).unwrap_or(0).try_into().ok()?);
        }
    }
    Some(out)
}
fn decode(mut data: &[u8]) -> Option<Vec<Occupant>> {
    let count = number(&mut data)?;
    let max_bees = 16;
    if count > max_bees {
        return None;
    }
    let mut bees = Vec::new();
    for _ in 0..count {
        let tag = Nbt::read_unnamed(&mut NbtReadHelper::new(&mut data))
            .ok()?
            .root_tag;
        let elapsed = number(&mut data)?;
        let min = number(&mut data)?;
        bees.push(Occupant::from_tag(tag, elapsed, min)?);
    }
    data.is_empty().then_some(bees)
}

pub(crate) fn sherds_nbt(parts: &[(i32, Vec<u8>)]) -> Option<NbtCompound> {
    if !parts.iter().any(|(k, _)| *k == 61) {
        return None;
    }
    let list = sherds(parts)
        .into_iter()
        .map(|item| pumpkin_nbt::tag::NbtTag::String(format!("minecraft:{}", item.registry_key)))
        .collect();
    let mut tag = NbtCompound::new();
    tag.put_list("sherds", list);
    Some(tag)
}

fn supports_copied_component(name: &str, key: i32) -> bool {
    let is_banner = name.ends_with("_banner") || name.ends_with("_wall_banner");
    let is_container = name.ends_with("shulker_box")
        || matches!(
            name,
            "dispenser"
                | "chest"
                | "furnace"
                | "brewing_stand"
                | "trapped_chest"
                | "hopper"
                | "dropper"
                | "barrel"
                | "smoker"
                | "blast_furnace"
        );
    match key {
        5 => {
            is_banner
                || is_container
                || matches!(
                    name,
                    "enchanting_table"
                        | "beacon"
                        | "bee_nest"
                        | "beehive"
                        | "player_head"
                        | "player_wall_head"
                )
        }
        6 | 9 | 15 | 59 => is_banner,
        57 | 58 => matches!(name, "player_head" | "player_wall_head"),
        61 => name == "decorated_pot",
        65 | 66 => name.ends_with("shulker_box"),
        _ => false,
    }
}

pub(crate) fn occupants_from_nbt(tags: &[pumpkin_nbt::tag::NbtTag]) -> Option<Vec<Occupant>> {
    let encoded = bees_from_nbt(tags)?;
    decode(&encoded)
}

impl Contents {
    pub(crate) fn capture(&mut self, ctx: &mut crate::block::DropContext) {
        ctx.copied = std::mem::take(&mut self.copied);
        if ctx.enchantment("silk_touch") == 0 || self.bees.is_empty() {
            return;
        }
        let mut bytes = vec![self.bees.len() as u8];
        for bee in &self.bees {
            let data = Nbt::new(String::new(), bee.tag()).write_unnamed();
            if data.len() > 65536 {
                return;
            }
            bytes.extend_from_slice(&data);
            put(&mut bytes, bee.elapsed);
            put(
                &mut bytes,
                bee.elapsed
                    .saturating_add(bee.remaining)
                    .min(i32::MAX as u32),
            );
        }
        ctx.copied.push((64, bytes));
        self.bees.clear();
    }
    pub(crate) fn placed(name: &str, id: u16, stack: &ItemStack) -> Option<(u16, Self)> {
        let mut contents = Self::default();
        let mut state_id = id;
        let hive = matches!(name, "bee_nest" | "beehive");
        let brushable = matches!(name, "suspicious_sand" | "suspicious_gravel");
        for (key, data) in &stack.patch.added {
            match *key {
                64 if hive => contents.bees = decode(data)?,
                63 if hive => {
                    let mut bytes = data.as_slice();
                    for _ in 0..number(&mut bytes)?.min(128) {
                        let k = string(&mut bytes)?;
                        let v = string(&mut bytes)?;
                        if k == "honey_level" && v.parse::<u8>().ok()? <= 5 {
                            state_id = crate::block::fixtures::state(
                                &pumpkin_data::block::Block::from_state_id(id)?,
                                id,
                                &[(k, v)],
                            );
                        }
                    }
                }
                49 if brushable => {
                    let tag = Nbt::read_unnamed(&mut NbtReadHelper::new(data.as_slice()))
                        .ok()?
                        .root_tag;
                    contents.brush = super::archaeology::from_nbt(&tag);
                }
                k if supports_copied_component(name, k) => {
                    contents.copied.push((k, data.clone()));
                }
                _ => {}
            }
        }
        Some((state_id, contents))
    }
    pub(crate) fn pot_nbt(&self) -> Option<NbtCompound> {
        sherds_nbt(&self.copied)
    }
    pub(crate) fn has_data(&self) -> bool {
        !self.initial_slots.is_empty()
            || !self.bees.is_empty()
            || !self.copied.is_empty()
            || self.brush.is_some()
    }

    pub(crate) fn snapshot_for_pick(
        &self,
        block: &pumpkin_data::block::Block,
        state_id: u16,
        out: &mut Components,
    ) {
        for (key, data) in &self.copied {
            if !out.iter().any(|(k, _)| k == key) {
                out.push((*key, data.clone()));
            }
        }
        if matches!(block.name, "beehive" | "bee_nest") {
            if !self.bees.is_empty() && !out.iter().any(|(k, _)| *k == 64) {
                let mut bytes = vec![self.bees.len() as u8];
                let mut ok = true;
                for bee in &self.bees {
                    let data = Nbt::new(String::new(), bee.tag()).write_unnamed();
                    if data.len() > 65536 {
                        ok = false;
                        break;
                    }
                    bytes.extend_from_slice(&data);
                    put(&mut bytes, bee.elapsed);
                    put(
                        &mut bytes,
                        bee.elapsed
                            .saturating_add(bee.remaining)
                            .min(i32::MAX as u32),
                    );
                }
                if ok {
                    out.push((64, bytes));
                }
            }
            if !out.iter().any(|(k, _)| *k == 63)
                && let Some(props) = block.properties(state_id)
            {
                let props = props.to_props();
                if props.iter().any(|(k, v)| k == "honey_level" && v != "0") {
                    copy_state(out, &props, &["honey_level"]);
                }
            }
        }
        if matches!(block.name, "suspicious_sand" | "suspicious_gravel")
            && !out.iter().any(|(k, _)| *k == 49)
            && let Some(tag) = self.brush.as_ref().and_then(|b| b.pick_nbt())
        {
            let bytes = Nbt::new(String::new(), tag).write_unnamed().to_vec();
            if bytes.len() <= 65536 {
                out.push((49, bytes));
            }
        }
    }
}
