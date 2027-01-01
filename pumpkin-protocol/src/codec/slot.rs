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

// Read an unnamed text component without allocating from untrusted array lengths.
// Keep the original NBT bytes intact, including styles and nested hover data.
fn text_nbt<'de, A: SeqAccess<'de>>(seq: &mut A, out: &mut Vec<u8>) -> Result<(), A::Error> {
    fn payload<E: de::Error>(
        read: &mut impl FnMut() -> Result<u8, E>,
        tag: u8,
        depth: u8,
    ) -> Result<(), E> {
        if depth > 32 {
            return Err(E::custom("text nesting limit"));
        }
        let bytes = match tag {
            1 => 1,
            2 => 2,
            3 | 5 => 4,
            4 | 6 => 8,
            8 => usize::from(u16::from_be_bytes([read()?, read()?])),
            7 | 9 | 11 | 12 => {
                let kind = if tag == 9 { read()? } else { 0 };
                let len = u32::from_be_bytes([read()?, read()?, read()?, read()?]) as usize;
                if len > 65536 {
                    return Err(E::custom("oversized text collection"));
                }
                if tag == 9 {
                    if len > 0 && !(1..=12).contains(&kind) {
                        return Err(E::custom("invalid text list"));
                    }
                    for _ in 0..len {
                        payload(read, kind, depth + 1)?;
                    }
                    return Ok(());
                }
                len * match tag {
                    11 => 4,
                    12 => 8,
                    _ => 1,
                }
            }
            10 => loop {
                let kind = read()?;
                if kind == 0 {
                    return Ok(());
                }
                payload(read, 8, depth + 1)?;
                payload(read, kind, depth + 1)?;
            },
            _ => return Err(E::custom("invalid text tag")),
        };
        for _ in 0..bytes {
            read()?;
        }
        Ok(())
    }
    let start = out.len();
    let mut read = || -> Result<u8, A::Error> {
        if out.len() - start >= 65536 || out.len() >= 1048576 {
            return Err(de::Error::custom("oversized text component"));
        }
        let b = seq
            .next_element::<u8>()?
            .ok_or_else(|| de::Error::custom("missing text component byte"))?;
        out.push(b);
        Ok(b)
    };
    let tag = read()?;
    if !matches!(tag, 8..=10) {
        return Err(de::Error::custom("invalid text root"));
    }
    payload(&mut read, tag, 0)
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
    macro_rules! signed_var {
        ($min:expr) => {{
            let mut n = 0u32;
            for shift in (0..=28).step_by(7) {
                let b = byte!();
                if shift == 28 && b > 15 {
                    return Err(de::Error::custom("invalid component integer"));
                }
                n |= u32::from(b & 127) << shift;
                if b < 128 {
                    break;
                }
            }
            let v = n as i32;
            if v < $min {
                return Err(de::Error::custom("component value out of range"));
            }
            v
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
        50 => {
            if var!(8) == 0 {
                // A direct instrument embeds a second holder for the sound.
                if var!(i32::MAX as u32) == 0 {
                    for _ in 0..var!(32767) {
                        byte!();
                    }
                    match byte!() {
                        0 => {}
                        1 => {
                            for _ in 0..4 {
                                byte!();
                            }
                        }
                        _ => return Err(de::Error::custom("invalid sound range flag")),
                    }
                }
                for _ in 0..8 {
                    byte!();
                }
                text_nbt(seq, &mut bytes)?;
            }
        }
        3 | 17 | 51 => {
            var!(i32::MAX as u32);
        }
        4 | 19 => {
            byte!();
        }
        13 => {
            for _ in 0..var!(256) {
                var!(31);
                for _ in 0..var!(32767) {
                    byte!();
                }
                for _ in 0..8 {
                    byte!();
                }
                var!(2);
                var!(9);
            }
            byte!();
        }
        21 => {
            var!(i32::MAX as u32);
            for _ in 0..5 {
                byte!();
            }
        }
        24 => {
            for _ in 0..4 {
                byte!();
            }
            if byte!() != 0 {
                for _ in 0..var!(32767) {
                    byte!();
                }
            }
        }
        27 => {
            var!(i32::MAX as u32);
        }
        52 => {
            if byte!() == 0 {
                for _ in 0..var!(32767) {
                    byte!();
                }
            } else if var!(65535) == 0 {
                return Err(de::Error::custom("unsupported inline jukebox song"));
            }
            byte!();
        }
        57 => {
            if byte!() != 0 {
                for _ in 0..var!(16) {
                    byte!();
                }
            }
            if byte!() != 0 {
                for _ in 0..16 {
                    byte!();
                }
            }
            for _ in 0..var!(16) {
                for _ in 0..var!(64) {
                    byte!();
                }
                for _ in 0..var!(32767) {
                    byte!();
                }
                if byte!() != 0 {
                    for _ in 0..var!(1024) {
                        byte!();
                    }
                }
            }
        }
        0 | 46..=49 => {
            text_nbt(seq, &mut bytes)?;
            if bytes.first() != Some(&10) {
                return Err(de::Error::custom("expected compound payload"));
            }
        }
        5 | 6 => text_nbt(seq, &mut bytes)?,
        7 | 25 | 31 | 58 => {
            for _ in 0..var!(32767) {
                byte!();
            }
        }
        14 => {
            for _ in 0..var!(256) * 4 {
                byte!();
            }
            for _ in 0..var!(256) {
                byte!();
            }
            for _ in 0..var!(256) {
                for _ in 0..var!(1024) {
                    byte!();
                }
            }
            for _ in 0..var!(256) * 4 {
                byte!();
            }
        }
        61 => {
            for _ in 0..var!(4) {
                var!(i32::MAX as u32);
            }
        }
        64 => {
            // The configured admission limit may be lower than a saved hive's population.
            for _ in 0..var!(16) {
                let start = bytes.len();
                text_nbt(seq, &mut bytes)?;
                if bytes.get(start) != Some(&10) {
                    return Err(de::Error::custom("invalid hive occupant"));
                }
                var!(i32::MAX as u32);
                var!(i32::MAX as u32);
            }
        }
        63 => {
            for _ in 0..var!(128) {
                for _ in 0..2 {
                    for _ in 0..var!(1024) {
                        byte!();
                    }
                }
            }
        }
        8 => {
            for _ in 0..var!(256) {
                text_nbt(seq, &mut bytes)?;
            }
        }
        34 => {
            for _ in 0..5 {
                byte!();
            }
        }
        35 => {
            for _ in 0..4 {
                byte!();
            }
        }
        9 | 60 => {
            var!(15);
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
                    signed_var!(-1);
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
        43 | 44 => {
            macro_rules! text {
                ($bound:expr) => {{
                    for _ in 0..var!($bound) {
                        byte!();
                    }
                }};
            }
            if id == 44 {
                text!(96);
                if byte!() != 0 {
                    text!(96);
                }
                text!(192);
                var!(3);
            }
            for _ in 0..var!(100) {
                for filtered in [false, true] {
                    if filtered && byte!() == 0 {
                        break;
                    }
                    if id == 43 {
                        text!(3072);
                    } else {
                        text_nbt(seq, &mut bytes)?;
                    }
                }
            }
            if id == 44 {
                byte!();
            }
        }
        42 => {
            for _ in 0..var!(64) {
                var!(65535);
                var!(i32::MAX as u32);
            }
        }
        54 => {
            if byte!() != 0 {
                for _ in 0..var!(32767) {
                    byte!();
                }
                for _ in 0..8 {
                    byte!();
                }
            }
            byte!();
        }
        59 => {
            for _ in 0..var!(256) {
                if var!(65535) == 0 {
                    for _ in 0..2 {
                        for _ in 0..var!(32767) {
                            byte!();
                        }
                    }
                }
                var!(15);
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
                    if patch.added.iter().any(|(added_id, _)| *added_id == id) {
                        return Err(de::Error::custom("duplicate component id"));
                    }
                    patch.added.push((id, component(&mut seq, id, 0)?));
                }
                for _ in 0..num_components_to_remove.0 {
                    let id = seq
                        .next_element::<VarInt>()?
                        .ok_or_else(|| de::Error::custom("removed component id"))?
                        .0;
                    if !(0..=66).contains(&id) {
                        return Err(de::Error::custom("invalid removed component id"));
                    }
                    if patch.removed.contains(&id)
                        || patch.added.iter().any(|(added_id, _)| *added_id == id)
                    {
                        return Err(de::Error::custom("duplicate component id"));
                    }
                    patch.removed.push(id);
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
