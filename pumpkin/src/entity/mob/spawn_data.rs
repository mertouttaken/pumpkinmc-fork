//! Dispenser item data is untrusted. Interpret only fields with a server-side
//! representation. The item fixes the species and the dispenser fixes position.
use crate::{
    entity::{Entity, EntityBase, animals::animal_kind},
    world::World,
};
use pumpkin_data::{entity::EntityType, item::Item};
use pumpkin_nbt::{
    compound::NbtCompound, deserializer::NbtReadHelper, get_nbt_string, tag::NbtTag as Tag,
};
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::item::ItemStack;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, atomic::Ordering::Relaxed};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct SpawnTraits {
    pub name: Option<SpawnName>,
    pub visible: bool,
    pub silent: bool,
    pub no_ai: bool,
    pub no_gravity: bool,
    pub glowing: bool,
    pub invulnerable: bool,
    pub persistent: bool,
    pub bucket: bool,
    pub baby: bool,
    pub variant: Option<i32>,
    pub color: u8,
    #[serde(default, skip_serializing_if = "zero_i64")]
    pub hunting_cooldown: i64,
}

fn zero_i64(v: &i64) -> bool {
    *v == 0
}

pub(crate) fn aquatic(n: &str) -> bool {
    matches!(
        n,
        "cod" | "salmon" | "tadpole" | "pufferfish" | "tropical_fish" | "axolotl"
    )
}

fn zombie_family(n: &str) -> bool {
    matches!(
        n,
        "zombie" | "husk" | "drowned" | "zombie_villager" | "zombified_piglin"
    )
}

const SALMON_SIZES: [&str; 3] = ["small", "medium", "large"];
const FROG_VARIANTS: [&str; 3] = ["temperate", "warm", "cold"];

impl SpawnTraits {
    // Only call on a new, unpublished entity. Derive size from the species on every load.
    pub(crate) fn install(self: Box<Self>, entity: &mut Entity) -> Option<()> {
        let kind = entity.entity_type;
        if !self.valid(kind.resource_name) {
            return None;
        }
        let scale = match (kind.resource_name, self.variant) {
            ("salmon", Some(0)) => 0.5,
            ("salmon", Some(2)) => 1.5,
            _ if self.baby => 0.5,
            _ => 1.0,
        };
        if scale != 1.0 {
            let mut size = entity.bounding_box_size.load();
            size.width = kind.dimension[0] * scale;
            size.height = kind.dimension[1] * scale;
            let pos = entity.pos.load();
            entity.bounding_box_size.store(size);
            entity
                .bounding_box
                .store(pumpkin_util::math::boundingbox::BoundingBox::new_from_pos(
                    pos.x, pos.y, pos.z, &size,
                ));
            entity.standing_eye_height = kind.eye_height * scale;
        }
        entity.invulnerable.store(self.invulnerable, Relaxed);
        entity.item_traits.set(self).ok()
    }

    pub(crate) fn valid(&self, n: &str) -> bool {
        if (self.bucket && !aquatic(n))
            || (self.baby && !zombie_family(n))
            || self.color > 15
            || (self.color != 0 && n != "sheep")
            || self.hunting_cooldown < 0
            || (self.hunting_cooldown != 0 && n != "axolotl")
            || self.name.as_ref().is_some_and(|s| !s.valid())
        {
            return false;
        }
        match (n, self.variant) {
            (_, None) => true,
            ("frog" | "salmon", Some(v)) => (0..=2).contains(&v),
            ("rabbit", Some(v)) => (0..=5).contains(&v),
            ("parrot", Some(v)) => (0..=4).contains(&v),
            ("horse", Some(v)) => (0..=6).contains(&(v & 255)) && (0..=4).contains(&(v >> 8)),
            ("axolotl", Some(v)) => (0..=4).contains(&v),
            ("tropical_fish", Some(v)) => {
                let [size, pattern, body, accent] = v.to_le_bytes();
                size <= 1 && pattern <= 5 && body <= 15 && accent <= 15
            }
            ("pufferfish", Some(v)) => (0..=2).contains(&v),
            _ => false,
        }
    }
}

impl Entity {
    pub(crate) fn wool_color(&self) -> i8 {
        self.item_traits.get().map_or(0, |t| t.color as i8)
    }
    pub(crate) fn wool(&self) -> Item {
        const WOOL: [Item; 16] = [
            Item::WHITE_WOOL,
            Item::ORANGE_WOOL,
            Item::MAGENTA_WOOL,
            Item::LIGHT_BLUE_WOOL,
            Item::YELLOW_WOOL,
            Item::LIME_WOOL,
            Item::PINK_WOOL,
            Item::GRAY_WOOL,
            Item::LIGHT_GRAY_WOOL,
            Item::CYAN_WOOL,
            Item::PURPLE_WOOL,
            Item::BLUE_WOOL,
            Item::BROWN_WOOL,
            Item::GREEN_WOOL,
            Item::RED_WOOL,
            Item::BLACK_WOOL,
        ];
        WOOL[self.wool_color() as usize].clone()
    }
}

// Read a flat, explicitly terminated compound. Never allocate nested arrays,
// passenger trees or inventory lists from a spawn component.
fn fields(mut bytes: &[u8]) -> Option<NbtCompound> {
    if bytes.len() > 65536 {
        return None;
    }
    let mut reader = NbtReadHelper::new(&mut bytes);
    if reader.get_u8_be().ok()? != 10 {
        return None;
    }
    let mut out = NbtCompound::new();
    loop {
        let ty = reader.get_u8_be().ok()?;
        if ty == 0 {
            break;
        }
        if !matches!(ty, 1..=6 | 8) || out.child_tags.len() >= 32 {
            return None;
        }
        let key = get_nbt_string(&mut reader).ok()?;
        if key.len() > 64 || out.get(&key).is_some() {
            return None;
        }
        out.put(&key, Tag::deserialize_data(&mut reader, ty).ok()?);
    }
    bytes.is_empty().then_some(out)
}

fn flag(t: &Tag) -> Option<bool> {
    match t {
        Tag::Byte(0) => Some(false),
        Tag::Byte(1) => Some(true),
        _ => None,
    }
}

// Retain literal names and formatting, never click events or dynamic selectors.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SpawnName {
    text: String,
    color: Option<String>,
    bold: Option<bool>,
    italic: Option<bool>,
    underlined: Option<bool>,
    strikethrough: Option<bool>,
    obfuscated: Option<bool>,
}

impl SpawnName {
    fn valid(&self) -> bool {
        self.text.len() <= 1024
            && self.color.as_deref().is_none_or(|c| {
                matches!(
                    c,
                    "black"
                        | "dark_blue"
                        | "dark_green"
                        | "dark_aqua"
                        | "dark_red"
                        | "dark_purple"
                        | "gold"
                        | "gray"
                        | "dark_gray"
                        | "blue"
                        | "green"
                        | "aqua"
                        | "red"
                        | "light_purple"
                        | "yellow"
                        | "white"
                ) || c
                    .strip_prefix('#')
                    .is_some_and(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            })
    }

    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut tag = NbtCompound::new();
        tag.put_string("text", self.text.clone());
        if let Some(color) = &self.color {
            tag.put_string("color", color.clone());
        }
        for (key, style) in [
            ("bold", self.bold),
            ("italic", self.italic),
            ("underlined", self.underlined),
            ("strikethrough", self.strikethrough),
            ("obfuscated", self.obfuscated),
        ] {
            if let Some(v) = style {
                tag.put_bool(key, v);
            }
        }
        pumpkin_nbt::Nbt::new(String::new(), tag)
            .write_unnamed()
            .to_vec()
    }
}

fn label(raw: &str) -> Option<SpawnName> {
    if raw.len() > 4096 {
        return None;
    }
    let text = match raw.trim_start().chars().next() {
        Some('{') => return serde_json::from_str(raw).ok(),
        Some('[') => return None,
        Some('"') => serde_json::from_str(raw).ok()?,
        _ => raw.to_owned(),
    };
    Some(SpawnName {
        text,
        ..Default::default()
    })
}

fn item_name(bytes: &[u8]) -> Option<SpawnName> {
    if bytes.first() == Some(&10) {
        let mut map = serde_json::Map::new();
        for (key, value) in fields(bytes)?.child_tags {
            let val = match value {
                Tag::String(s) => serde_json::Value::String(s),
                _ => serde_json::Value::Bool(flag(&value)?),
            };
            map.insert(key, val);
        }
        return serde_json::from_value(serde_json::Value::Object(map)).ok();
    }
    let mut rest = bytes.strip_prefix(&[8])?;
    let text = get_nbt_string(&mut NbtReadHelper::new(&mut rest)).ok()?;
    rest.is_empty().then_some(SpawnName {
        text,
        ..Default::default()
    })
}

pub(crate) async fn from_item(
    world: &Arc<World>,
    kind: EntityType,
    pos: Vector3<f64>,
    stack: &ItemStack,
    bucket: bool,
) -> Option<Arc<dyn EntityBase>> {
    let n = kind.resource_name;
    let suffix = if bucket { "_bucket" } else { "_spawn_egg" };
    if n == "phantom"
        || (bucket && !aquatic(n))
        || stack.item.registry_key.strip_suffix(suffix) != Some(n)
        || stack
            .patch
            .added
            .iter()
            .any(|(key, _)| matches!(key, 5 | 47..=49 | 62) && stack.patch.removed.contains(key))
    {
        return None;
    }
    let mut data = SpawnTraits {
        bucket,
        ..Default::default()
    };
    let mut payload = None;
    let mut title = None;
    for (key, bytes) in &stack.patch.added {
        match *key {
            5 if title.is_none() => title = Some(item_name(bytes)?),
            47 if !bucket && payload.is_none() => payload = Some(fields(bytes)?),
            48 if bucket && payload.is_none() => payload = Some(fields(bytes)?),
            5 | 47..=49 | 62 => return None,
            _ => {}
        }
    }
    if !bucket && payload.is_none() && title.is_none() {
        return Some(super::from_type(kind, pos, world).await);
    }
    let mut health = None;
    let mut age = 0;
    let mut sheared = false;
    let mut powered = false;
    let mut brown = false;
    let mut from_spawner = false;
    for (key, value) in payload.unwrap_or_default().child_tags {
        match key.as_str() {
            "id" => {
                let id = value.extract_string()?;
                if id.strip_prefix("minecraft:").unwrap_or(id) != n {
                    return None;
                }
            }
            "CustomName" => data.name = Some(label(value.extract_string()?)?),
            "CustomNameVisible" => data.visible = flag(&value)?,
            "PumpkinFromSpawner" if bucket => from_spawner = flag(&value)?,
            "NoAI" => data.no_ai = flag(&value)?,
            "NoGravity" => data.no_gravity = flag(&value)?,
            "Silent" => data.silent = flag(&value)?,
            "Glowing" => data.glowing = flag(&value)?,
            "Invulnerable" => data.invulnerable = flag(&value)?,
            "PersistenceRequired" => data.persistent = flag(&value)?,
            "FromBucket" if aquatic(n) => data.bucket = flag(&value)? || bucket,
            "Health" => {
                let h = match value {
                    Tag::Float(v) => v,
                    Tag::Double(v) => v as f32,
                    Tag::Int(v) => v as f32,
                    Tag::Short(v) => f32::from(v),
                    Tag::Byte(v) => f32::from(v),
                    _ => return None,
                };
                if !h.is_finite() || h <= 0. {
                    return None;
                }
                health = Some(h.min(kind.max_health.unwrap_or(20.)));
            }
            "Age" if animal_kind(n) || matches!(n, "villager" | "tadpole") => {
                age = value.extract_int()?;
                if n == "tadpole" && !(0..=super::TADPOLE_TICKS).contains(&age) {
                    return None;
                }
            }
            "IsBaby" if zombie_family(n) => data.baby = flag(&value)?,
            "type" if n == "salmon" => {
                let size = value.extract_string()?;
                data.variant = Some(SALMON_SIZES.iter().position(|s| *s == size)? as i32);
            }
            "variant" if n == "frog" => {
                let raw = value.extract_string()?;
                let key = raw.strip_prefix("minecraft:").unwrap_or(raw);
                data.variant = Some(FROG_VARIANTS.iter().position(|s| *s == key)? as i32);
            }
            "RabbitType" if n == "rabbit" => data.variant = Some(value.extract_int()?),
            "Type" if n == "mooshroom" => {
                brown = match value.extract_string()?.as_str() {
                    "brown" => true,
                    "red" => false,
                    _ => return None,
                }
            }
            "HuntingCooldown" if n == "axolotl" => {
                data.hunting_cooldown = match value {
                    Tag::Long(v) => v,
                    Tag::Int(v) => i64::from(v),
                    Tag::Short(v) => i64::from(v),
                    Tag::Byte(v) => i64::from(v),
                    _ => return None,
                };
            }
            "Color" if n == "sheep" => data.color = value.extract_byte()?.try_into().ok()?,
            "Sheared" if n == "sheep" => sheared = flag(&value)?,
            "powered" if n == "creeper" => powered = flag(&value)?,
            "Variant"
                if matches!(n, "axolotl" | "tropical_fish" | "horse" | "parrot")
                    && data.variant.is_none() =>
            {
                data.variant = Some(value.extract_int()?)
            }
            "BucketVariantTag" if n == "tropical_fish" && data.variant.is_none() => {
                data.variant = Some(value.extract_int()?)
            }
            "PuffState" if n == "pufferfish" => data.variant = Some(value.extract_int()?),
            _ => return None,
        }
    }
    data.name = data.name.or(title);
    let cooldown = data.hunting_cooldown;
    let mut entity = world.create_entity(pos, kind);
    Box::new(data).install(&mut entity)?;
    let target = super::from_entity(entity).await;
    let m = target.mob()?;
    if let Some(h) = health {
        m.living_entity.health.store(h);
    }
    m.from_spawner.store(from_spawner, Relaxed);
    if powered || brown {
        m.special.variant.store(true, Relaxed);
    }
    {
        let mut animal = m.animal.lock().await;
        animal.age = age;
        animal.hunting_cooldown = cooldown;
        animal.sheared = if sheared { 400 } else { 0 };
    }
    Some(target)
}

pub(crate) fn bucket_stack(
    m: &crate::entity::mob::MobEntity,
    animal: &crate::entity::animals::Animal,
) -> Option<ItemStack> {
    let e = &m.living_entity.entity;
    let n = e.entity_type.resource_name;
    if !aquatic(n) {
        return None;
    }
    let item = Item::from_registry_key(&format!("{n}_bucket"))?;
    let mut stack = ItemStack::new(1, item);
    let age = animal.age;
    let traits = e.item_traits.get();
    if let Some(name) = traits.and_then(|t| t.name.as_ref()) {
        stack.patch.added.push((5, name.encode()));
    }
    let mut tag = NbtCompound::new();
    tag.put_float("Health", m.living_entity.health.load());
    let invulnerable = e.invulnerable.load(Relaxed) || traits.is_some_and(|t| t.invulnerable);
    for (key, enabled) in [
        ("NoAI", traits.is_some_and(|t| t.no_ai)),
        ("Silent", traits.is_some_and(|t| t.silent)),
        ("NoGravity", traits.is_some_and(|t| t.no_gravity)),
        ("Glowing", traits.is_some_and(|t| t.glowing)),
        ("Invulnerable", invulnerable),
        ("CustomNameVisible", traits.is_some_and(|t| t.visible)),
        ("PersistenceRequired", traits.is_some_and(|t| t.persistent)),
        ("PumpkinFromSpawner", m.from_spawner.load(Relaxed)),
    ] {
        if enabled {
            tag.put_bool(key, true);
        }
    }
    match n {
        "axolotl" => {
            tag.put_int("Age", age);
            tag.put_long("HuntingCooldown", animal.hunting_cooldown);
            tag.put_int("Variant", traits.and_then(|t| t.variant).unwrap_or(0));
        }
        "salmon" => {
            if let Some(v) = traits.and_then(|t| t.variant) {
                tag.put_string(
                    "type",
                    SALMON_SIZES.get(usize::try_from(v).ok()?)?.to_string(),
                );
            }
        }
        "tadpole" => {
            tag.put_int("Age", age.clamp(0, super::TADPOLE_TICKS));
        }
        "tropical_fish" => {
            if let Some(v) = traits.and_then(|t| t.variant) {
                tag.put_int("BucketVariantTag", v);
            }
        }
        "pufferfish" => {
            if let Some(v) = traits.and_then(|t| t.variant) {
                tag.put_int("PuffState", v);
            }
        }
        _ => {}
    }
    let bytes = pumpkin_nbt::Nbt::new(String::new(), tag)
        .write_unnamed()
        .to_vec();
    stack.patch.added.push((48, bytes));
    Some(stack)
}
