//! Convert Java item components to the payloads consumed by the protocol 769 slot codec.
use super::{stack, varint};
use pumpkin_nbt::{compound::NbtCompound, serializer::WriteAdaptor, tag::NbtTag as Tag};
use pumpkin_world::item::ItemStack;
use serde_json::Value;
use std::sync::LazyLock;

fn vanilla(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn string(out: &mut Vec<u8>, text: &str, limit: usize) -> Option<()> {
    if text.len() > limit {
        return None;
    }
    varint(out, text.len());
    out.extend_from_slice(text.as_bytes());
    Some(())
}

fn json_tag(value: &Value, depth: u8) -> Option<Tag> {
    if depth > 30 {
        return None;
    }
    Some(match value {
        Value::String(s) if s.len() < 20000 => Tag::String(s.clone()),
        Value::Bool(b) => Tag::Byte(i8::from(*b)),
        Value::Number(n) => Tag::Int(n.as_i64()?.try_into().ok()?),
        Value::Object(map) => {
            let mut tag = NbtCompound::new();
            for (key, v) in map {
                if key.len() > 1024 {
                    return None;
                }
                tag.put(key, json_tag(v, depth + 1)?);
            }
            Tag::Compound(tag)
        }
        Value::Array(arr) => {
            let mut tags = vec![];
            for value in arr {
                let tag = json_tag(value, depth + 1)?;
                // Mixed text and compound children need one homogeneous NBT list.
                tags.push(if let Tag::String(s) = tag {
                    let mut t = NbtCompound::new();
                    t.put_string("text", s);
                    Tag::Compound(t)
                } else {
                    tag
                });
            }
            if tags
                .windows(2)
                .any(|w| w[0].get_type_id() != w[1].get_type_id())
            {
                return None;
            }
            Tag::List(tags.into_boxed_slice())
        }
        _ => return None,
    })
}

fn text(out: &mut Vec<u8>, value: &Tag) -> Option<()> {
    let json: Value = serde_json::from_str(value.extract_string()?).ok()?;
    let tag = json_tag(&json, 0)?;
    if !matches!(tag, Tag::Compound(_) | Tag::String(_) | Tag::List(_)) {
        return None;
    }
    let start = out.len();
    tag.serialize(&mut WriteAdaptor::new(&mut *out)).ok()?;
    (out.len() - start <= 65536 && out.len() <= 1048576).then_some(())
}

fn effect(out: &mut Vec<u8>, tag: &NbtCompound, depth: u8) -> Option<()> {
    if depth >= 16 {
        return None;
    }
    if depth == 0 {
        let effect = pumpkin_data::entity::EffectType::from_name(vanilla(tag.get_string("id")?))?;
        varint(out, effect as usize);
    }
    let amp = tag
        .get_int("amplifier")
        .unwrap_or_else(|| i32::from(tag.get_byte("amplifier").unwrap_or(0)));
    varint(out, usize::from(u8::try_from(amp).ok()?));
    varint(out, tag.get_int("duration").unwrap_or(0).try_into().ok()?);
    let particles = tag.get_bool("show_particles").unwrap_or(true);
    out.extend([
        tag.get_bool("ambient").unwrap_or(false) as u8,
        particles as u8,
        tag.get_bool("show_icon").unwrap_or(particles) as u8,
    ]);
    let hidden = tag.get_compound("hidden_effect");
    out.push(hidden.is_some() as u8);
    if let Some(hidden) = hidden {
        effect(out, hidden, depth + 1)?;
    }
    Some(())
}

fn potion(out: &mut Vec<u8>, data: &NbtCompound) -> Option<()> {
    const POTIONS: &str = "water mundane thick awkward night_vision long_night_vision invisibility long_invisibility leaping long_leaping strong_leaping fire_resistance long_fire_resistance swiftness long_swiftness strong_swiftness slowness long_slowness strong_slowness turtle_master long_turtle_master strong_turtle_master water_breathing long_water_breathing healing strong_healing harming strong_harming poison long_poison strong_poison regeneration long_regeneration strong_regeneration strength long_strength strong_strength weakness long_weakness luck slow_falling long_slow_falling wind_charged weaving oozing infested";
    let name = data.get_string("potion");
    out.push(name.is_some() as u8);
    if let Some(name) = name {
        varint(
            out,
            POTIONS
                .split_whitespace()
                .position(|k| k == vanilla(name))?,
        );
    }
    let color = data.get_int("custom_color");
    out.push(color.is_some() as u8);
    if let Some(color) = color {
        out.extend(color.to_be_bytes());
    }
    let effects = data.get_list("custom_effects").unwrap_or_default();
    if effects.len() > 64 {
        return None;
    }
    varint(out, effects.len());
    for tag in effects {
        effect(out, tag.extract_compound()?, 0)?;
    }
    let custom = data.get_string("custom_name");
    out.push(custom.is_some() as u8);
    if let Some(name) = custom {
        string(out, name, 4096)?;
    }
    Some(())
}

fn explosion(out: &mut Vec<u8>, data: &NbtCompound) -> Option<()> {
    let shape = data
        .get_string("shape")
        .map_or("small_ball", String::as_str);
    varint(
        out,
        ["small_ball", "large_ball", "star", "creeper", "burst"]
            .iter()
            .position(|s| *s == shape)?,
    );
    for key in ["colors", "fade_colors"] {
        let colors = data.get_int_array(key).unwrap_or_default();
        if colors.len() > 256 {
            return None;
        }
        varint(out, colors.len());
        for color in colors {
            out.extend(color.to_be_bytes());
        }
    }
    out.extend([
        data.get_bool("has_trail").unwrap_or(false) as u8,
        data.get_bool("has_twinkle").unwrap_or(false) as u8,
    ]);
    Some(())
}

fn color(name: &str) -> Option<u8> {
    "white orange magenta light_blue yellow lime pink gray light_gray cyan purple blue brown green red black".split_whitespace().position(|n|n==name).map(|n|n as u8)
}

fn filtered(out: &mut Vec<u8>, tag: &Tag, limit: Option<usize>) -> Option<()> {
    let emit = |v: &Tag, out: &mut Vec<u8>| match limit {
        Some(max) => string(out, v.extract_string()?, max),
        None => text(out, v),
    };
    if let Some(data) = tag.extract_compound() {
        emit(data.get("raw")?, out)?;
        let filtered = data.get("filtered");
        out.push(filtered.is_some() as u8);
        if let Some(v) = filtered {
            emit(v, out)?;
        }
    } else {
        emit(tag, out)?;
        out.push(0);
    }
    Some(())
}

fn flag(data: &NbtCompound, name: &str, default: bool) -> Option<u8> {
    match data.get(name) {
        None => Some(default as u8),
        Some(t) => match t.extract_byte()? {
            0 => Some(0),
            1 => Some(1),
            _ => None,
        },
    }
}

fn identifier(out: &mut Vec<u8>, value: &str) -> Option<()> {
    let (ns, path) = value.split_once(':').unwrap_or(("minecraft", value));
    let valid = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-".contains(&b);
    if ns.is_empty()
        || path.is_empty()
        || !ns.bytes().all(valid)
        || !path.bytes().all(|b| b == b'/' || valid(b))
    {
        return None;
    }
    string(out, &format!("{ns}:{path}"), 32767)
}

fn profile(out: &mut Vec<u8>, tag: &Tag) -> Option<()> {
    let data = tag.extract_compound();
    let name = match data {
        Some(d) if d.get("name").is_none() => None,
        Some(d) => Some(d.get_string("name")?),
        None => Some(tag.extract_string()?),
    };
    out.push(name.is_some() as u8);
    if let Some(name) = name {
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_graphic()) {
            return None;
        }
        string(out, name, 16)?;
    }
    let uuid = data.and_then(|d| d.get("id"));
    out.push(uuid.is_some() as u8);
    if let Some(uuid) = uuid {
        let words = uuid.extract_int_array()?;
        if words.len() != 4 {
            return None;
        }
        for word in words {
            out.extend(word.to_be_bytes());
        }
    }
    let props = match data.and_then(|d| d.get("properties")) {
        None => &[][..],
        Some(t) => t.extract_list()?,
    };
    if props.len() > 16 {
        return None;
    }
    varint(out, props.len());
    for p in props {
        let p = p.extract_compound()?;
        string(out, p.get_string("name")?, 64)?;
        string(out, p.get_string("value")?, 32767)?;
        out.push(p.get("signature").is_some() as u8);
        if let Some(s) = p.get("signature") {
            string(out, s.extract_string()?, 1024)?;
        }
    }
    Some(())
}

fn attributes(out: &mut Vec<u8>, tag: &Tag) -> Option<()> {
    // Protocol 769 IDs follow the registry order in assets/attributes.json.
    const ATTRIBUTES: [&str; 32] = [
        "armor",
        "armor_toughness",
        "attack_damage",
        "attack_knockback",
        "attack_speed",
        "block_break_speed",
        "block_interaction_range",
        "burning_time",
        "explosion_knockback_resistance",
        "entity_interaction_range",
        "fall_damage_multiplier",
        "flying_speed",
        "follow_range",
        "gravity",
        "jump_strength",
        "knockback_resistance",
        "luck",
        "max_absorption",
        "max_health",
        "mining_efficiency",
        "movement_efficiency",
        "movement_speed",
        "oxygen_bonus",
        "safe_fall_distance",
        "scale",
        "sneaking_speed",
        "spawn_reinforcements",
        "step_height",
        "submerged_mining_speed",
        "sweeping_damage_ratio",
        "tempt_range",
        "water_movement_efficiency",
    ];
    let (list, show) = if let Some(data) = tag.extract_compound() {
        (
            data.get_list("modifiers")?,
            flag(data, "show_in_tooltip", true)?,
        )
    } else {
        (tag.extract_list()?, 1)
    };
    if list.len() > 256 {
        return None;
    }
    varint(out, list.len());
    for m in list {
        let m = m.extract_compound()?;
        let key = vanilla(m.get_string("type")?);
        varint(out, ATTRIBUTES.iter().position(|&k| k == key)?);
        identifier(out, m.get_string("id")?)?;
        let amount = m.get_double("amount")?;
        if !amount.is_finite() {
            return None;
        }
        out.extend(amount.to_be_bytes());
        out.push(match m.get_string("operation")?.as_str() {
            "add_value" => 0,
            "add_multiplied_base" => 1,
            "add_multiplied_total" => 2,
            _ => return None,
        });
        let slot = match m.get("slot") {
            None => "any",
            Some(t) => t.extract_string()?.as_str(),
        };
        out.push(
            [
                "any", "mainhand", "offhand", "hand", "feet", "legs", "chest", "head", "armor",
                "body",
            ]
            .iter()
            .position(|&s| s == slot)? as u8,
        );
    }
    out.push(show);
    Some(())
}

pub(super) fn apply(item: &mut ItemStack, key: &str, tag: &Tag, parent: Option<i32>) -> Option<()> {
    let mut out = vec![];
    let key = vanilla(key);
    if let Some(removed) = key.strip_prefix('!') {
        if !tag.extract_compound()?.child_tags.is_empty() {
            return None;
        }
        // Registry order for Java protocol 769.
        const TYPES: &str = "custom_data max_stack_size max_damage damage unbreakable custom_name item_name item_model lore rarity enchantments can_place_on can_break attribute_modifiers custom_model_data hide_additional_tooltip hide_tooltip repair_cost creative_slot_lock enchantment_glint_override intangible_projectile food consumable use_remainder use_cooldown damage_resistant tool enchantable equippable repairable glider tooltip_style death_protection stored_enchantments dyed_color map_color map_id map_decorations map_post_processing charged_projectiles bundle_contents potion_contents suspicious_stew_effects writable_book_content written_book_content trim debug_stick_state entity_data bucket_entity_data block_entity_data instrument ominous_bottle_amplifier jukebox_playable recipes lodestone_tracker firework_explosion fireworks profile note_block_sound banner_patterns base_color pot_decorations container block_state bees lock container_loot";
        item.patch.removed.push(
            TYPES
                .split_whitespace()
                .position(|s| s == vanilla(removed))? as i32,
        );
        return Some(());
    }
    let id = match key {
        "profile" => {
            profile(&mut out, tag)?;
            57
        }
        "attribute_modifiers" => {
            attributes(&mut out, tag)?;
            13
        }
        "food" => {
            let d = tag.extract_compound()?;
            if d.child_tags
                .iter()
                .any(|(k, _)| !matches!(k.as_str(), "nutrition" | "saturation" | "can_always_eat"))
            {
                return None;
            }
            varint(&mut out, d.get_int("nutrition")?.try_into().ok()?);
            let saturation = d.get_float("saturation")?;
            if !saturation.is_finite() || saturation < 0. {
                return None;
            }
            out.extend(saturation.to_be_bytes());
            out.push(flag(d, "can_always_eat", false)?);
            21
        }
        "use_cooldown" => {
            let d = tag.extract_compound()?;
            let seconds = d.get_float("seconds")?;
            if !seconds.is_finite() || seconds <= 0. {
                return None;
            }
            out.extend(seconds.to_be_bytes());
            out.push(d.get("cooldown_group").is_some() as u8);
            if let Some(t) = d.get("cooldown_group") {
                identifier(&mut out, t.extract_string()?)?;
            }
            24
        }
        "damage_resistant" => {
            identifier(
                &mut out,
                tag.extract_compound()?
                    .get_string("types")?
                    .strip_prefix('#')?,
            )?;
            25
        }
        "enchantable" => {
            let value = tag.extract_compound()?.get_int("value")?;
            if value <= 0 {
                return None;
            }
            varint(&mut out, value as usize);
            27
        }
        "jukebox_playable" => {
            let d = tag.extract_compound()?;
            let name = vanilla(d.get_string("song")?);
            pumpkin_registry::SYNCED_REGISTRIES
                .jukebox_song
                .get_index_of(name)?;
            out.push(0); // Resource key, not an inline holder.
            identifier(&mut out, name)?;
            out.push(flag(d, "show_in_tooltip", true)?);
            52
        }
        "custom_data" | "debug_stick_state" | "entity_data" | "bucket_entity_data"
        | "block_entity_data" => {
            tag.extract_compound()?;
            tag.serialize(&mut WriteAdaptor::new(&mut out)).ok()?;
            if out.len() > 65536 {
                return None;
            }
            match key {
                "custom_data" => 0,
                "debug_stick_state" => 46,
                "entity_data" => 47,
                "bucket_entity_data" => 48,
                _ => 49,
            }
        }
        "item_model" | "tooltip_style" | "note_block_sound" => {
            string(&mut out, tag.extract_string()?, 32767)?;
            match key {
                "item_model" => 7,
                "tooltip_style" => 31,
                _ => 58,
            }
        }
        "custom_model_data" => {
            let data = tag.extract_compound()?;
            for name in ["floats", "flags", "strings", "colors"] {
                let entries = match data.get(name) {
                    None => &[][..],
                    Some(t) => t.extract_list()?,
                };
                if entries.len() > 256 {
                    return None;
                }
                varint(&mut out, entries.len());
                for entry in entries {
                    match name {
                        "floats" => out.extend(entry.extract_float()?.to_be_bytes()),
                        "flags" => out.push(entry.extract_bool()? as u8),
                        "strings" => string(&mut out, entry.extract_string()?, 1024)?,
                        _ => out.extend(entry.extract_int()?.to_be_bytes()),
                    }
                }
            }
            14
        }
        "bees" => {
            out = crate::block::interactive::bees_from_nbt(tag.extract_list()?)?;
            64
        }
        "pot_decorations" => {
            let parts = tag.extract_list()?;
            if parts.len() > 4 {
                return None;
            }
            varint(&mut out, parts.len());
            for part in parts {
                let item =
                    pumpkin_data::item::Item::from_registry_key(vanilla(part.extract_string()?))?;
                if item.registry_key != "brick" && !item.registry_key.ends_with("_pottery_sherd") {
                    return None;
                }
                varint(&mut out, usize::from(item.id));
            }
            61
        }
        "block_state" => {
            let pairs = &tag.extract_compound()?.child_tags;
            if pairs.len() > 128 {
                return None;
            }
            varint(&mut out, pairs.len());
            for (name, value) in pairs {
                string(&mut out, name, 1024)?;
                string(&mut out, value.extract_string()?, 1024)?;
            }
            63
        }
        "custom_name" | "item_name" => {
            text(&mut out, tag)?;
            if key == "custom_name" { 5 } else { 6 }
        }
        "lore" => {
            let lines = tag.extract_list()?;
            if lines.len() > 256 {
                return None;
            }
            varint(&mut out, lines.len());
            for line in lines {
                text(&mut out, line)?;
            }
            8
        }
        "rarity" => {
            out.push(
                ["common", "uncommon", "rare", "epic"]
                    .iter()
                    .position(|k| *k == tag.extract_string().map_or("", String::as_str))?
                    as u8,
            );
            9
        }
        "hide_additional_tooltip" => 15,
        "hide_tooltip" => 16,
        "repair_cost" | "map_id" | "ominous_bottle_amplifier" => {
            let n = tag.extract_int()?;
            if key == "ominous_bottle_amplifier" && n > 4 {
                return None;
            }
            varint(&mut out, n.try_into().ok()?);
            match key {
                "repair_cost" => 17,
                "map_id" => 36,
                _ => 51,
            }
        }
        "creative_slot_lock" => 18,
        "enchantment_glint_override" => {
            out.push(tag.extract_bool()? as u8);
            19
        }
        "glider" => 30,
        "dyed_color" => {
            let data = tag.extract_compound();
            let rgb = tag.extract_int().or_else(|| data?.get_int("rgb"))?;
            out.extend(rgb.to_be_bytes());
            out.push(
                data.and_then(|d| d.get_bool("show_in_tooltip"))
                    .unwrap_or(true) as u8,
            );
            34
        }
        "map_color" => {
            out.extend(tag.extract_int()?.to_be_bytes());
            35
        }
        "charged_projectiles" | "bundle_contents" | "container" => {
            let id = match key {
                "charged_projectiles" => 39,
                "bundle_contents" => 40,
                _ => 62,
            };
            if parent.is_some_and(|outer| id == 62 || outer != 62) {
                return None;
            }
            let entries = tag.extract_list()?;
            if entries.len() > 64 {
                return None;
            }
            let mut slots = vec![None; if id == 62 { 27 } else { entries.len() }];
            for (i, entry) in entries.iter().enumerate() {
                let data = entry.extract_compound()?;
                let (index, inner) = if id == 62 {
                    (
                        usize::try_from(data.get_int("slot")?).ok()?,
                        data.get_compound("item")?,
                    )
                } else {
                    (i, data)
                };
                let slot = slots.get_mut(index)?;
                if slot.is_some() {
                    return None;
                }
                *slot = Some(stack(inner, Some(id))?);
            }
            crate::net::workstations::pack(item, id, &slots);
            return Some(());
        }
        "potion_contents" => {
            potion(&mut out, tag.extract_compound()?)?;
            41
        }
        "suspicious_stew_effects" => {
            let effects = tag.extract_list()?;
            if effects.len() > 64 {
                return None;
            }
            varint(&mut out, effects.len());
            for e in effects {
                let data = e.extract_compound()?;
                varint(
                    &mut out,
                    pumpkin_data::entity::EffectType::from_name(vanilla(data.get_string("id")?))?
                        as usize,
                );
                varint(
                    &mut out,
                    data.get_int("duration").unwrap_or(160).try_into().ok()?,
                );
            }
            42
        }
        "writable_book_content" | "written_book_content" => {
            let data = tag.extract_compound()?;
            let written = key == "written_book_content";
            if written {
                filtered(&mut out, data.get("title")?, Some(96))?;
                string(&mut out, data.get_string("author")?, 192)?;
                let generation = data.get_int("generation").unwrap_or(0);
                if !(0..=3).contains(&generation) {
                    return None;
                }
                out.push(generation as u8);
            }
            let pages = data.get_list("pages").unwrap_or_default();
            if pages.len() > 100 {
                return None;
            }
            varint(&mut out, pages.len());
            for page in pages {
                filtered(&mut out, page, (!written).then_some(3072))?;
            }
            if written {
                out.push(data.get_bool("resolved").unwrap_or(false) as u8);
                44
            } else {
                43
            }
        }
        "trim" => {
            static REGISTRY: LazyLock<Value> = LazyLock::new(|| {
                serde_json::from_str(include_str!("../../../assets/synced_registries.json"))
                    .expect("registry")
            });
            let data = tag.extract_compound()?;
            for (field, registry) in [("material", "trim_material"), ("pattern", "trim_pattern")] {
                let name = vanilla(data.get_string(field)?);
                varint(
                    &mut out,
                    REGISTRY[registry]
                        .as_object()?
                        .keys()
                        .position(|k| k == name)?
                        + 1,
                );
            }
            out.push(data.get_bool("show_in_tooltip").unwrap_or(true) as u8);
            45
        }
        "instrument" => {
            if let Some(name) = tag.extract_string() {
                varint(
                    &mut out,
                    pumpkin_registry::SYNCED_REGISTRIES
                        .instrument
                        .get_index_of(vanilla(name))?
                        + 1,
                );
            } else {
                let data = tag.extract_compound()?;
                let sound = data.get("sound_event")?;
                out.push(0);
                let fixed = sound.extract_compound();
                let name = if let Some(sound) = fixed {
                    sound.get_string("sound_id")?
                } else {
                    sound.extract_string()?
                };
                out.push(0);
                string(&mut out, name, 32767)?;
                if let Some(range) = fixed.and_then(|s| s.get_float("range")) {
                    if !range.is_finite() || range <= 0. {
                        return None;
                    }
                    out.push(1);
                    out.extend(range.to_be_bytes());
                } else {
                    out.push(0);
                }
                for field in ["use_duration", "range"] {
                    let value = data.get_float(field)?;
                    if !value.is_finite() || value <= 0. {
                        return None;
                    }
                    out.extend(value.to_be_bytes());
                }
                text(&mut out, data.get("description")?)?;
            }
            50
        }
        "lodestone_tracker" => {
            let data = tag.extract_compound()?;
            let target = data.get_compound("target");
            out.push(target.is_some() as u8);
            if let Some(target) = target {
                string(&mut out, target.get_string("dimension")?, 32767)?;
                let [x, y, z] = target.get_int_array("pos")? else {
                    return None;
                };
                let packed = ((i64::from(*x) & 0x3ffffff) << 38)
                    | ((i64::from(*z) & 0x3ffffff) << 12)
                    | (i64::from(*y) & 0xfff);
                out.extend(packed.to_be_bytes());
            }
            out.push(data.get_bool("tracked").unwrap_or(true) as u8);
            54
        }
        "firework_explosion" => {
            explosion(&mut out, tag.extract_compound()?)?;
            55
        }
        "fireworks" => {
            let data = tag.extract_compound()?;
            varint(
                &mut out,
                usize::from(data.get_byte("flight_duration").unwrap_or(0) as u8),
            );
            let effects = data.get_list("explosions").unwrap_or_default();
            if effects.len() > 256 {
                return None;
            }
            varint(&mut out, effects.len());
            for e in effects {
                explosion(&mut out, e.extract_compound()?)?;
            }
            56
        }
        "banner_patterns" => {
            let list = tag.extract_list()?;
            if list.len() > 256 {
                return None;
            }
            varint(&mut out, list.len());
            for e in list {
                let data = e.extract_compound()?;
                let name = vanilla(data.get_string("pattern")?);
                varint(
                    &mut out,
                    pumpkin_registry::SYNCED_REGISTRIES
                        .banner_pattern
                        .get_index_of(name)?
                        + 1,
                );
                out.push(color(data.get_string("color")?)?);
            }
            59
        }
        "base_color" => {
            out.push(color(tag.extract_string()?)?);
            60
        }
        _ => return None,
    };
    item.patch.added.push((id, out));
    Some(())
}
