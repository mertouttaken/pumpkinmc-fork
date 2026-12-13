use crate::VarInt;
use pumpkin_data::item::Item;
use pumpkin_world::item::ItemStack;
use serde::ser::SerializeSeq;
use serde::{
    Deserialize, Serialize, Serializer,
    de::{self, SeqAccess},
};

#[derive(Debug, Clone)]
pub struct Slot {
    pub item_count: VarInt,
    item_id: Option<VarInt>,
    patch: pumpkin_world::item::ComponentPatch,
}

// Component payloads have no length prefix. Consume exactly one typed value so
// subsequent slots in a container click stay aligned.
fn component<'de, A: SeqAccess<'de>>(seq: &mut A, id: i32, depth: u8) -> Result<Vec<u8>, A::Error> {
    let mut bytes = Vec::new();
    macro_rules! byte {
        () => {{
            let b = seq
                .next_element::<u8>()?
                .ok_or_else(|| de::Error::custom("missing component byte"))?;
            bytes.push(b);
            b
        }};
    }
    macro_rules! var {
        ($max:expr) => {{
            let mut n = 0u32;
            for shift in (0..=28).step_by(7) {
                let b = byte!();
                if shift == 28 && b > 7 {
                    return Err(de::Error::custom("invalid component integer"));
                }
                n |= u32::from(b & 127) << shift;
                if b < 128 {
                    break;
                }
            }
            if n > $max {
                return Err(de::Error::custom("component value out of range"));
            }
            n
        }};
    }
    match id {
        36 | 38 => {
            var!(2147483647);
        }
        45 => {
            if var!(256) == 0 || var!(256) == 0 {
                return Err(de::Error::custom("inline trim"));
            }
            byte!();
        }
        39 | 40 | 62 => {
            if depth >= 3 {
                return Err(de::Error::custom("container nesting limit"));
            }
            for _ in 0..var!(64) {
                let count = var!(99);
                if count == 0 {
                    continue;
                }
                var!(65535);
                let added = var!(67);
                let removed = var!(67);
                for _ in 0..added {
                    let kind = var!(66) as i32;
                    if kind == 62 || (id != 62 && matches!(kind, 39 | 40)) {
                        return Err(de::Error::custom("nested container"));
                    }
                    let nested = component(seq, kind, depth + 1)?;
                    bytes.extend_from_slice(&nested);
                }
                for _ in 0..removed {
                    var!(66);
                }
            }
        }
        3 | 17 | 51 => {
            var!(i32::MAX as u32);
        }
        4 | 19 => {
            byte!();
        }
        // Item name for typed spawners, encoded as an unnamed NBT string.
        6 => {
            if byte!() != 8 {
                return Err(de::Error::custom("unsupported item name format"));
            }
            let len = u16::from_be_bytes([byte!(), byte!()]);
            if len > 4096 {
                return Err(de::Error::custom("item name too long"));
            }
            for _ in 0..len {
                byte!();
            }
        }
        15 | 16 | 18 | 30 => {}
        10 | 33 => {
            for _ in 0..var!(256) {
                var!(65535);
                var!(255);
            }
            byte!();
        }
        41 => {
            if byte!() != 0 {
                var!(65535);
            }
            if byte!() != 0 {
                for _ in 0..4 {
                    byte!();
                }
            }
            for _ in 0..var!(64) {
                var!(65535);
                for depth in 0..16 {
                    var!(255);
                    var!(i32::MAX as u32);
                    byte!();
                    byte!();
                    byte!();
                    if byte!() == 0 {
                        break;
                    }
                    if depth == 15 {
                        return Err(de::Error::custom("nested potion effects"));
                    }
                }
            }
            if byte!() != 0 {
                for _ in 0..var!(4096) {
                    byte!();
                }
            }
        }
        42 => {
            for _ in 0..var!(64) {
                var!(65535);
                var!(i32::MAX as u32);
            }
        }
        55 | 56 => {
            let count = if id == 56 {
                var!(255);
                var!(256)
            } else {
                1
            };
            for _ in 0..count {
                var!(4);
                for _ in 0..2 {
                    for _ in 0..var!(256) * 4 {
                        byte!();
                    }
                }
                byte!();
                byte!();
            }
        }
        _ => {
            return Err(de::Error::custom(format!(
                "unsupported item component {id}"
            )));
        }
    }
    Ok(bytes)
}

impl<'de> Deserialize<'de> for Slot {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: de::Deserializer<'de>,
    {
        struct Visitor;
        impl<'de> de::Visitor<'de> for Visitor {
            type Value = Slot;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a valid VarInt encoded in a byte sequence")
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let item_count = seq
                    .next_element::<VarInt>()?
                    .ok_or(de::Error::custom("Failed to decode VarInt"))?;
                if item_count.0 == 0 {
                    return Ok(Slot::empty());
                }
                let item_id = seq
                    .next_element::<VarInt>()?
                    .ok_or(de::Error::custom("Failed to decode VarInt"))?;
                let num_components_to_add = seq
                    .next_element::<VarInt>()?
                    .ok_or(de::Error::custom("Failed to decode VarInt"))?;
                let num_components_to_remove = seq
                    .next_element::<VarInt>()?
                    .ok_or(de::Error::custom("Failed to decode VarInt"))?;
                if !(0..=67).contains(&num_components_to_add.0)
                    || !(0..=67).contains(&num_components_to_remove.0)
                {
                    return Err(de::Error::custom("invalid component count"));
                }
                let mut patch = pumpkin_world::item::ComponentPatch::default();
                for _ in 0..num_components_to_add.0 {
                    let id = seq
                        .next_element::<VarInt>()?
                        .ok_or_else(|| de::Error::custom("component id"))?
                        .0;
                    patch.added.push((id, component(&mut seq, id, 0)?));
                }
                for _ in 0..num_components_to_remove.0 {
                    patch.removed.push(
                        seq.next_element::<VarInt>()?
                            .ok_or_else(|| de::Error::custom("removed component id"))?
                            .0,
                    );
                }
                Ok(Slot {
                    item_count,
                    item_id: Some(item_id),
                    patch,
                })
            }
        }

        deserializer.deserialize_seq(Visitor)
    }
}

impl Serialize for Slot {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut s = serializer.serialize_seq(None)?;
        s.serialize_element(&self.item_count)?;
        if let Some(id) = self.item_id.filter(|_| self.item_count.0 > 0) {
            s.serialize_element(&id)?;
            s.serialize_element(&VarInt(self.patch.added.len() as i32))?;
            s.serialize_element(&VarInt(self.patch.removed.len() as i32))?;
            for (id, bytes) in &self.patch.added {
                s.serialize_element(&VarInt(*id))?;
                s.serialize_element(bytes)?;
            }
            for id in &self.patch.removed {
                s.serialize_element(&VarInt(*id))?;
            }
        }
        s.end()
    }
}

impl Slot {
    pub fn new(item_id: u16, count: u32) -> Self {
        Slot {
            item_count: count.into(),
            item_id: Some((item_id as i32).into()),
            patch: pumpkin_world::item::ComponentPatch {
                added: Vec::new(),
                removed: Vec::new(),
            },
        }
    }

    pub fn to_stack(self) -> Result<Option<ItemStack>, &'static str> {
        let item_id = self.item_id;
        let Some(item_id) = item_id else {
            return Ok(None);
        };
        let item_id = item_id.0.try_into().map_err(|_| "Item id too large")?;
        let item = Item::from_id(item_id).ok_or("Item id invalid")?;
        if self.item_count.0 > item.components.max_stack_size as i32 {
            Err("Oversized stack")
        } else {
            let stack = ItemStack {
                patch: self.patch,
                item,
                item_count: self
                    .item_count
                    .0
                    .try_into()
                    .map_err(|_| "Stack count too large")?,
            };
            Ok(Some(stack))
        }
    }

    pub const fn empty() -> Self {
        Slot {
            item_count: VarInt(0),
            item_id: None,
            patch: pumpkin_world::item::ComponentPatch {
                added: Vec::new(),
                removed: Vec::new(),
            },
        }
    }
}

impl From<&ItemStack> for Slot {
    fn from(item: &ItemStack) -> Self {
        let mut slot = Slot::new(item.item.id, item.item_count as u32);
        slot.patch = item.patch.clone();
        slot
    }
}

impl From<Option<&ItemStack>> for Slot {
    fn from(item: Option<&ItemStack>) -> Self {
        item.map(Slot::from).unwrap_or(Slot::empty())
    }
}

// impl From<&Option<ItemStack>> for Slot {
//     fn from(item: &Option<ItemStack>) -> Self {
//         item.map(|stack| Self::from(&stack))
//             .unwrap_or(Slot::empty())
//     }
// }
