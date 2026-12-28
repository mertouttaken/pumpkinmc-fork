//! Explicit, one-time migration of a trusted Java overworld before players join.
use super::SavedFurnace;
use crate::block::fixtures::prop;
use pumpkin_data::{block::Block, item::Item};
use pumpkin_nbt::{Nbt, compound::NbtCompound, deserializer::NbtReadHelper};
use pumpkin_util::math::{position::BlockPos, vector2::Vector2};
use pumpkin_world::{
    chunk::{ChunkData, format::anvil::AnvilChunkFile},
    data::write_bytes_atomic,
    item::ItemStack,
};
use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::Path,
};

type Pos = [i32; 3];
struct Candidate {
    record: SavedFurnace,
    partner: Option<(Pos, bool)>,
    incomplete: bool,
}

fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason.to_owned())
}

fn varint(out: &mut Vec<u8>, mut n: usize) {
    while n >= 128 {
        out.push((n as u8) | 128);
        n >>= 7;
    }
    out.push(n as u8);
}

#[path = "vanilla_components.rs"]
mod components;

// Never turn unsupported components into ordinary, stackable items.
pub(super) fn stack(tag: &NbtCompound, parent: Option<i32>) -> Option<ItemStack> {
    // Do not silently reinterpret pre-component item data as a plain item.
    if tag.get("tag").is_some() || tag.get("Count").is_some() {
        return None;
    }
    let name = tag.get_string("id")?;
    let item = Item::from_registry_key(name.strip_prefix("minecraft:").unwrap_or(name))?;
    let count = match tag.get("count") {
        Some(value) => u8::try_from(value.extract_int()?).ok()?,
        None => 1,
    };
    if count == 0 || count > item.components.max_stack_size || item.id == Item::AIR.id {
        return None;
    }
    let mut result = ItemStack::new(count, item);
    if tag.get("components").is_some() {
        let components = &tag.get_compound("components")?.child_tags;
        if components.len() > 67 {
            return None;
        }
        let mut names = HashSet::new();
        for (key, value) in components {
            let key = key.strip_prefix("minecraft:").unwrap_or(key);
            if key.starts_with("minecraft:") {
                return None;
            }
            let name = key.strip_prefix('!').unwrap_or(key);
            if !names.insert(name.strip_prefix("minecraft:").unwrap_or(name)) {
                return None;
            }
            match key {
                "damage" => {
                    let mut payload = Vec::new();
                    varint(&mut payload, value.extract_int()?.try_into().ok()?);
                    result.patch.added.push((3, payload));
                }
                "unbreakable" => {
                    let data = value.extract_compound()?;
                    result.patch.added.push((
                        4,
                        vec![u8::from(data.get_bool("show_in_tooltip").unwrap_or(true))],
                    ));
                }
                "enchantments" | "stored_enchantments" => {
                    let data = value.extract_compound()?;
                    let levels = &data.get_compound("levels")?.child_tags;
                    let mut payload = Vec::new();
                    if levels.len() > 256 {
                        return None;
                    }
                    varint(&mut payload, levels.len());
                    let mut enchanted = HashSet::new();
                    for (name, level) in levels {
                        let name = name.strip_prefix("minecraft:").unwrap_or(name);
                        if !enchanted.insert(name) {
                            return None;
                        }
                        varint(
                            &mut payload,
                            pumpkin_registry::SYNCED_REGISTRIES
                                .enchantment
                                .get_index_of(name)?,
                        );
                        let level = u8::try_from(level.extract_int()?).ok()?;
                        if level == 0 {
                            return None;
                        }
                        varint(&mut payload, level.into());
                    }
                    payload.push(u8::from(data.get_bool("show_in_tooltip").unwrap_or(true)));
                    result
                        .patch
                        .added
                        .push((if key == "enchantments" { 10 } else { 33 }, payload));
                }
                _ => components::apply(&mut result, key, value, parent)?,
            }
        }
    }
    let mut unique = HashSet::new();
    if result.patch.added.iter().any(|(id, _)| !unique.insert(*id))
        || result.patch.removed.iter().any(|id| !unique.insert(*id))
    {
        return None;
    }
    // Nested stacks are covered by the outer slot. Check the same codec that
    // will read menu packets and unpack stored containers before publishing.
    if parent.is_none() && (!result.patch.added.is_empty() || !result.patch.removed.is_empty()) {
        use pumpkin_protocol::{
            codec::slot::Slot,
            ser::{deserializer::Deserializer, serializer::Serializer},
        };
        use serde::{Deserialize, Serialize};
        let mut bytes = Vec::new();
        Slot::from(&result)
            .serialize(&mut Serializer::new(&mut bytes))
            .ok()?;
        let mut input = bytes.as_slice();
        let decoded = Slot::deserialize(&mut Deserializer::new(&mut input))
            .ok()?
            .to_stack()
            .ok()??;
        if !input.is_empty() || decoded != result || decoded.item_count != count {
            return None;
        }
    }
    Some(result)
}

// Java stores recipe resource names. The fork stores the canonical input ID
// for each expanded recipe. Validate the lookup against the active recipe table.
fn furnace_history(tag: &NbtCompound, block: &str) -> Option<BTreeMap<u16, u32>> {
    let mut counts = BTreeMap::<u16, u32>::new();
    if tag.get("RecipesUsed").is_none() {
        return Some(counts);
    }
    let kind = crate::block::blocks::furnace::recipe_kind(block)?;
    for (name, value) in &tag.get_compound("RecipesUsed")?.child_tags {
        let input = match name.trim_start_matches("minecraft:") {
            "baked_potato" => "potato",
            "baked_potato_from_smoking" => "potato",
            "black_glazed_terracotta" => "black_terracotta",
            "blue_glazed_terracotta" => "blue_terracotta",
            "brick" => "clay_ball",
            "brown_glazed_terracotta" => "brown_terracotta",
            "charcoal" => "oak_log",
            "coal_from_blasting_coal_ore" => "coal_ore",
            "coal_from_blasting_deepslate_coal_ore" => "deepslate_coal_ore",
            "coal_from_smelting_coal_ore" => "coal_ore",
            "coal_from_smelting_deepslate_coal_ore" => "deepslate_coal_ore",
            "cooked_beef" => "beef",
            "cooked_beef_from_smoking" => "beef",
            "cooked_chicken" => "chicken",
            "cooked_chicken_from_smoking" => "chicken",
            "cooked_cod" => "cod",
            "cooked_cod_from_smoking" => "cod",
            "cooked_mutton" => "mutton",
            "cooked_mutton_from_smoking" => "mutton",
            "cooked_porkchop" => "porkchop",
            "cooked_porkchop_from_smoking" => "porkchop",
            "cooked_rabbit" => "rabbit",
            "cooked_rabbit_from_smoking" => "rabbit",
            "cooked_salmon" => "salmon",
            "cooked_salmon_from_smoking" => "salmon",
            "copper_ingot_from_blasting_copper_ore" => "copper_ore",
            "copper_ingot_from_blasting_deepslate_copper_ore" => "deepslate_copper_ore",
            "copper_ingot_from_blasting_raw_copper" => "raw_copper",
            "copper_ingot_from_smelting_copper_ore" => "copper_ore",
            "copper_ingot_from_smelting_deepslate_copper_ore" => "deepslate_copper_ore",
            "copper_ingot_from_smelting_raw_copper" => "raw_copper",
            "cracked_deepslate_bricks" => "deepslate_bricks",
            "cracked_deepslate_tiles" => "deepslate_tiles",
            "cracked_nether_bricks" => "nether_bricks",
            "cracked_polished_blackstone_bricks" => "polished_blackstone_bricks",
            "cracked_stone_bricks" => "stone_bricks",
            "cyan_glazed_terracotta" => "cyan_terracotta",
            "deepslate" => "cobbled_deepslate",
            "diamond_from_blasting_deepslate_diamond_ore" => "deepslate_diamond_ore",
            "diamond_from_blasting_diamond_ore" => "diamond_ore",
            "diamond_from_smelting_deepslate_diamond_ore" => "deepslate_diamond_ore",
            "diamond_from_smelting_diamond_ore" => "diamond_ore",
            "dried_kelp_from_smelting" => "kelp",
            "dried_kelp_from_smoking" => "kelp",
            "emerald_from_blasting_deepslate_emerald_ore" => "deepslate_emerald_ore",
            "emerald_from_blasting_emerald_ore" => "emerald_ore",
            "emerald_from_smelting_deepslate_emerald_ore" => "deepslate_emerald_ore",
            "emerald_from_smelting_emerald_ore" => "emerald_ore",
            "glass" => "sand",
            "gold_ingot_from_blasting_deepslate_gold_ore" => "deepslate_gold_ore",
            "gold_ingot_from_blasting_gold_ore" => "gold_ore",
            "gold_ingot_from_blasting_nether_gold_ore" => "nether_gold_ore",
            "gold_ingot_from_blasting_raw_gold" => "raw_gold",
            "gold_ingot_from_smelting_deepslate_gold_ore" => "deepslate_gold_ore",
            "gold_ingot_from_smelting_gold_ore" => "gold_ore",
            "gold_ingot_from_smelting_nether_gold_ore" => "nether_gold_ore",
            "gold_ingot_from_smelting_raw_gold" => "raw_gold",
            "gold_nugget_from_blasting" => "golden_pickaxe",
            "gold_nugget_from_smelting" => "golden_pickaxe",
            "gray_glazed_terracotta" => "gray_terracotta",
            "green_dye" => "cactus",
            "green_glazed_terracotta" => "green_terracotta",
            "iron_ingot_from_blasting_deepslate_iron_ore" => "deepslate_iron_ore",
            "iron_ingot_from_blasting_iron_ore" => "iron_ore",
            "iron_ingot_from_blasting_raw_iron" => "raw_iron",
            "iron_ingot_from_smelting_deepslate_iron_ore" => "deepslate_iron_ore",
            "iron_ingot_from_smelting_iron_ore" => "iron_ore",
            "iron_ingot_from_smelting_raw_iron" => "raw_iron",
            "iron_nugget_from_blasting" => "iron_pickaxe",
            "iron_nugget_from_smelting" => "iron_pickaxe",
            "lapis_lazuli_from_blasting_deepslate_lapis_ore" => "deepslate_lapis_ore",
            "lapis_lazuli_from_blasting_lapis_ore" => "lapis_ore",
            "lapis_lazuli_from_smelting_deepslate_lapis_ore" => "deepslate_lapis_ore",
            "lapis_lazuli_from_smelting_lapis_ore" => "lapis_ore",
            "light_blue_glazed_terracotta" => "light_blue_terracotta",
            "light_gray_glazed_terracotta" => "light_gray_terracotta",
            "lime_dye_from_smelting" => "sea_pickle",
            "lime_glazed_terracotta" => "lime_terracotta",
            "magenta_glazed_terracotta" => "magenta_terracotta",
            "nether_brick" => "netherrack",
            "netherite_scrap" => "ancient_debris",
            "netherite_scrap_from_blasting" => "ancient_debris",
            "orange_glazed_terracotta" => "orange_terracotta",
            "pink_glazed_terracotta" => "pink_terracotta",
            "popped_chorus_fruit" => "chorus_fruit",
            "purple_glazed_terracotta" => "purple_terracotta",
            "quartz" => "nether_quartz_ore",
            "quartz_from_blasting" => "nether_quartz_ore",
            "red_glazed_terracotta" => "red_terracotta",
            "redstone_from_blasting_deepslate_redstone_ore" => "deepslate_redstone_ore",
            "redstone_from_blasting_redstone_ore" => "redstone_ore",
            "redstone_from_smelting_deepslate_redstone_ore" => "deepslate_redstone_ore",
            "redstone_from_smelting_redstone_ore" => "redstone_ore",
            "resin_brick" => "resin_clump",
            "smooth_basalt" => "basalt",
            "smooth_quartz" => "quartz_block",
            "smooth_red_sandstone" => "red_sandstone",
            "smooth_sandstone" => "sandstone",
            "smooth_stone" => "stone",
            "sponge" => "wet_sponge",
            "stone" => "cobblestone",
            "terracotta" => "clay",
            "white_glazed_terracotta" => "white_terracotta",
            "yellow_glazed_terracotta" => "yellow_terracotta",
            _ => return None,
        };
        let id = Item::from_registry_key(input)?.id;
        let recipe = crate::net::recipes::cooking_recipe(kind, id)?;
        let entry = counts.entry(recipe.counter_key).or_default();
        *entry = entry.checked_add(value.extract_int()?.try_into().ok()?)?;
    }
    Some(counts)
}

// Diagnostics describe source slots only. Never use them as an import queue.
#[derive(serde::Serialize)]
struct ArchivedSlot {
    pos: Pos,
    slot: usize,
    item: String,
    components: Vec<String>,
}

fn convert(
    tag: &NbtCompound,
    pos: Pos,
    block: &Block,
    state: u16,
    archived: &mut Vec<ArchivedSlot>,
) -> Option<Candidate> {
    let name = block.name;
    let id = tag.get_string("id")?;
    let id = id.strip_prefix("minecraft:").unwrap_or(id);
    if id != name && !(id == "shulker_box" && name.ends_with("shulker_box")) {
        return None;
    }
    if tag.get("LootTable").is_some() || tag.get("Lock").is_some() || tag.get("lock").is_some() {
        return None;
    }
    let size = match name {
        "chest" | "trapped_chest" | "barrel" => 27,
        n if n.ends_with("shulker_box") => 27,
        "dispenser" | "dropper" | "crafter" => 9,
        "hopper" | "brewing_stand" => 5,
        "furnace" | "blast_furnace" | "smoker" => 3,
        _ => return None,
    };
    let storage = if name == "crafter" { 10 } else { size };
    let mut record = SavedFurnace {
        pos,
        second: None,
        block: name.into(),
        disabled: 0,
        slots: vec![None; storage],
        patches: vec![Default::default(); storage],
        cooking: None,
        brew: (0, 0, 0),
    };
    // Check slot ownership independently of conversion success. A duplicate
    // must invalidate the layout even when its first item was unsupported.
    let entries = tag.get_list("Items")?;
    if entries.len() > size {
        return None;
    }
    let mut seen = 0u32;
    let mut rejected = false;
    for entry in entries {
        let item = entry.extract_compound()?;
        let slot = usize::try_from(item.get_byte("Slot")?).ok()?;
        if slot >= size || seen & (1 << slot) != 0 {
            return None;
        }
        seen |= 1 << slot;
        let Some(value) = stack(item, None) else {
            rejected = true;
            archived.push(ArchivedSlot {
                pos,
                slot,
                item: item.get_string("id").cloned().unwrap_or_default(),
                components: item
                    .get_compound("components")
                    .map(|c| c.child_tags.iter().map(|(k, _)| k.clone()).collect())
                    .unwrap_or_default(),
            });
            continue;
        };
        record.slots[slot] = Some((value.item.registry_key.into(), value.item_count));
        record.patches[slot] = value.patch;
    }
    // Never run a machine with missing fuel, ingredients or output. Wait
    // until double chest pairing to decide whether any slots survived.
    if rejected && size != 27 {
        return None;
    }
    if name == "crafter" {
        for &slot in tag.get_int_array("disabled_slots").unwrap_or_default() {
            if !(0..9).contains(&slot) || record.slots[slot as usize].is_some() {
                return None;
            }
            record.disabled |= 1 << slot;
        }
    }
    let input = |slot: usize| {
        record.slots[slot]
            .as_ref()
            .and_then(|(key, _)| Item::from_registry_key(key))
            .map_or(0, |i| i.id)
    };
    if name == "brewing_stand" {
        record.brew = (
            i16::from(tag.get_byte("Fuel").unwrap_or(0).max(0)),
            tag.get_short("BrewTime").unwrap_or(0).max(0),
            input(3),
        );
    }
    if size == 3 {
        let ticks = |key| tag.get_short(key).unwrap_or(0).max(0) as u16;
        let burn = ticks("BurnTime");
        record.cooking = Some((
            burn,
            tag.get_short("BurnTimeTotal")
                .and_then(|n| u16::try_from(n).ok())
                .unwrap_or_else(|| {
                    let ticks = record.slots[1]
                        .as_ref()
                        .map_or(0, |(key, _)| crate::block::blocks::furnace::fuel_ticks(key));
                    if name == "furnace" { ticks } else { ticks / 2 }
                })
                .max(burn),
            ticks("CookTime"),
            ticks("CookTimeTotal"),
            input(0),
            furnace_history(tag, name)?,
        ));
    }
    let mut partner = None;
    if matches!(name, "chest" | "trapped_chest") {
        let side = prop(block, state, "type");
        if side != "single" {
            let (dx, dz) = match prop(block, state, "facing").as_str() {
                "north" => (1, 0),
                "east" => (0, 1),
                "south" => (-1, 0),
                "west" => (0, -1),
                _ => return None,
            };
            let sign = if side == "left" {
                1
            } else if side == "right" {
                -1
            } else {
                return None;
            };
            partner = Some((
                [pos[0] + sign * dx, pos[1], pos[2] + sign * dz],
                side == "right",
            ));
        }
    }
    Some(Candidate {
        record,
        partner,
        incomplete: rejected,
    })
}

fn collect(
    raw: &[u8],
    region: (i32, i32),
    index: usize,
    pending: &mut BTreeMap<Pos, Candidate>,
    interactive: &mut BTreeMap<Pos, (String, crate::block::interactive::Contents)>,
    seen: &mut HashSet<Pos>,
    archived: &mut Vec<ArchivedSlot>,
) -> io::Result<()> {
    let root = Nbt::read(&mut NbtReadHelper::new(raw))
        .map_err(|e| invalid(&e.to_string()))?
        .root_tag;
    if root.get("block_entities").is_none() {
        return Ok(());
    }
    let entries = root
        .get_list("block_entities")
        .ok_or_else(|| invalid("Invalid block_entities"))?;
    if entries.is_empty() {
        return Ok(());
    }
    if root.get_int("DataVersion") != Some(4189) {
        return Err(invalid("Expected Java 1.21.4 DataVersion 4189"));
    }
    let coord = |key| {
        root.get_int(key)
            .ok_or_else(|| invalid("Missing chunk coordinates"))
    };
    let at = Vector2::new(coord("xPos")?, coord("zPos")?);
    if AnvilChunkFile::get_region_coords(&at) != region
        || AnvilChunkFile::get_chunk_index(&at) != index
    {
        return Err(invalid("Incorrect region or chunk index"));
    }
    let chunk = ChunkData::from_bytes(raw, at).map_err(|e| invalid(&e.to_string()))?;
    for entry in entries {
        let tag = entry
            .extract_compound()
            .ok_or_else(|| invalid("Bad block entity"))?;
        let has_items = tag.get("Items").is_some();
        let block_entity_id = tag
            .get_string("id")
            .map(|s| s.strip_prefix("minecraft:").unwrap_or(s));
        let maybe_interactive = matches!(
            block_entity_id,
            Some("brushable_block" | "beehive" | "decorated_pot")
        );
        if !has_items && !maybe_interactive {
            continue;
        }
        let coordinate = |key| {
            tag.get_int(key)
                .ok_or_else(|| invalid("Missing block position"))
        };
        let pos = [coordinate("x")?, coordinate("y")?, coordinate("z")?];
        let block_pos = BlockPos::new(pos[0], pos[1], pos[2]);
        let (owner, relative) = block_pos.chunk_and_chunk_relative_position();
        if owner != at
            || !(-64..320).contains(&pos[1])
            || !(-30000000..30000000).contains(&pos[0])
            || !(-30000000..30000000).contains(&pos[2])
            || !seen.insert(pos)
        {
            return Err(invalid("Duplicate or invalid block entity position"));
        }
        let state = chunk
            .get_block(relative.into())
            .ok_or_else(|| invalid("Missing block state"))?;
        let block = Block::from_state_id(state).ok_or_else(|| invalid("Unknown block state"))?;
        if has_items {
            if let Some(candidate) = convert(tag, pos, &block, state, archived) {
                pending.insert(pos, candidate);
            } else {
                log::warn!("Unsupported inventory at {pos:?} retained only in the import archive");
            }
        } else if let Some(contents) =
            crate::block::interactive::import_interactive_entry(block.name, tag)
        {
            interactive.insert(pos, (block.name.to_owned(), contents));
        }
    }
    Ok(())
}

pub(super) fn run(root: &Path) -> io::Result<()> {
    let archive = root.join("pumpkin-vanilla-1.21.4");
    let receipt = archive.join("committed.json");
    let dest = root.join("pumpkin-furnaces-v1.json");
    if receipt.try_exists()? {
        if !dest.try_exists()? {
            return Err(invalid("Missing inventory file after migration"));
        }
        return Ok(());
    }
    if !matches!(
        pumpkin_config::advanced_config().chunk.format,
        pumpkin_config::chunk::ChunkFormat::Anvil
    ) {
        return Err(invalid("Java inventory import requires Anvil storage"));
    }
    let mut records: Vec<SavedFurnace> = match fs::read(&dest) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e),
    };
    let occupied: HashSet<_> = records
        .iter()
        .flat_map(|r| std::iter::once(r.pos).chain(r.second))
        .collect();
    let mut pending = BTreeMap::new();
    let mut interactive = BTreeMap::new();
    let mut seen = HashSet::new();
    let mut archived = Vec::new();
    fs::create_dir_all(&archive)?;
    // Freeze the source file set before the first sidecar write. A retry may
    // have already published positions, so a changed set is not a fresh import.
    let mut files = Vec::new();
    for entry in fs::read_dir(root.join("region"))? {
        let file = entry?.file_name();
        if file.to_string_lossy().ends_with(".mca") {
            files.push(
                file.into_string()
                    .map_err(|_| invalid("Invalid region name"))?,
            );
        }
    }
    if files.is_empty() {
        return Err(invalid("No Java region files to import"));
    }
    files.sort();
    let manifest = archive.join("regions.json");
    let resumed = manifest.try_exists()?;
    if resumed {
        if serde_json::from_slice::<Vec<String>>(&fs::read(&manifest)?)? != files {
            return Err(invalid(
                "Region file set changed during interrupted migration",
            ));
        }
    } else {
        for entry in fs::read_dir(&archive)? {
            let file = entry?.file_name();
            if file.to_string_lossy().ends_with(".mca")
                && files
                    .binary_search(&file.to_string_lossy().into_owned())
                    .is_err()
            {
                return Err(invalid("Archived region missing from import source"));
            }
        }
    }
    let regions = files.len();
    for file in &files {
        let name = file.as_str();
        let parts: Vec<_> = name.split('.').collect();
        let ["r", x, z, "mca"] = parts.as_slice() else {
            return Err(invalid("Invalid region name"));
        };
        let region = (
            x.parse().map_err(|_| invalid("Invalid region X"))?,
            z.parse().map_err(|_| invalid("Invalid region Z"))?,
        );
        let bytes = fs::read(root.join("region").join(file))?;
        let backup = archive.join(file);
        if backup.try_exists()? {
            if fs::read(&backup)? != bytes {
                return Err(invalid("Region changed during interrupted migration"));
            }
        } else {
            write_bytes_atomic(&backup, &bytes)?;
        }
        AnvilChunkFile::visit_region(bytes, |index, raw| {
            collect(
                raw,
                region,
                index,
                &mut pending,
                &mut interactive,
                &mut seen,
                &mut archived,
            )
        })?;
    }
    let before = records.len();
    for pos in pending.keys().copied().collect::<Vec<_>>() {
        if occupied.contains(&pos) {
            continue;
        }
        let Some(candidate) = pending.get(&pos) else {
            continue;
        };
        if let Some((other, first)) = candidate.partner {
            if !first {
                continue;
            }
            if occupied.contains(&other)
                || !pending.get(&other).is_some_and(|mate| {
                    mate.partner == Some((pos, false))
                        && mate.record.block == candidate.record.block
                })
            {
                log::warn!("Skipping incomplete or conflicting double chest at {pos:?}");
                continue;
            }
            let mate = &pending[&other];
            if (candidate.incomplete || mate.incomplete)
                && candidate
                    .record
                    .slots
                    .iter()
                    .chain(&mate.record.slots)
                    .all(Option::is_none)
            {
                continue;
            }
            let mut record = pending.remove(&pos).unwrap().record;
            let mate = pending.remove(&other).unwrap().record;
            record.second = Some(other);
            record.slots.extend(mate.slots);
            record.patches.extend(mate.patches);
            records.push(record);
        } else if !candidate.incomplete || candidate.record.slots.iter().any(Option::is_some) {
            records.push(pending.remove(&pos).unwrap().record);
        }
    }
    let added = records.len() - before;
    let bytes = serde_json::to_vec(&records)?;
    // Validate through the actual loader before committing. A retry after publication
    // but before the receipt sees all published positions as already occupied.
    super::restore_records(records)?;
    if !resumed {
        write_bytes_atomic(&manifest, &serde_json::to_vec(&files)?)?;
    }
    archived.sort_by_key(|s| (s.pos, s.slot));
    write_bytes_atomic(
        &archive.join("archived-slots.json"),
        &serde_json::to_vec(&archived)?,
    )?;
    if !archived.is_empty() {
        log::warn!(
            "{} unconverted Java item slots. See pumpkin-vanilla-1.21.4/archived-slots.json",
            archived.len()
        );
    }
    write_bytes_atomic(&dest, &bytes)?;
    let interactive_added = crate::block::interactive::merge_imported_devices(root, interactive)?;
    let summary = serde_json::json!({
        "regions": regions,
        "archived_slots": archived.len(),
        "source_inventories": seen.len(),
        "added": added,
        "interactive_added": interactive_added,
    });
    write_bytes_atomic(&receipt, &serde_json::to_vec(&summary)?)?;
    log::info!("Java inventory import completed: {summary}");
    Ok(())
}
