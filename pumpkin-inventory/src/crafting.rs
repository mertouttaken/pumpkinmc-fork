use std::collections::BTreeMap;
use std::sync::LazyLock;

use pumpkin_data::{
    entity::EffectType,
    item::Item,
    tag::{RegistryKey, get_tag_values},
};
use pumpkin_registry::{RECIPES, RecipeResult, SYNCED_REGISTRIES, flatten_3x3};
use pumpkin_util::registry::{RegistryEntryList, TagType};
use pumpkin_world::item::ItemStack;

const COMPONENT_DAMAGE: i32 = 3;
const COMPONENT_UNBREAKABLE: i32 = 4;
const COMPONENT_MAX_DAMAGE: i32 = 2;
const COMPONENT_ENCHANTMENTS: i32 = 10;
const COMPONENT_DYED_COLOR: i32 = 34;
const COMPONENT_MAP_ID: i32 = 36;
const COMPONENT_MAP_POST_PROCESSING: i32 = 38;
const COMPONENT_POTION_CONTENTS: i32 = 41;
const COMPONENT_SUSPICIOUS_STEW_EFFECTS: i32 = 42;
const COMPONENT_WRITTEN_BOOK_CONTENT: i32 = 44;
const COMPONENT_FIREWORK_EXPLOSION: i32 = 55;
const COMPONENT_FIREWORKS: i32 = 56;
const COMPONENT_BANNER_PATTERNS: i32 = 59;
const COMPONENT_BASE_COLOR: i32 = 60;
const COMPONENT_POT_DECORATIONS: i32 = 61;

struct DyeInfo {
    name: &'static str,
    index: u8,
    diffuse_rgb: u32,
    firework_rgb: i32,
}

const DYES: [DyeInfo; 16] = [
    DyeInfo {
        name: "white",
        index: 0,
        diffuse_rgb: 0xF9FFFE,
        firework_rgb: 0xF0F0F0,
    },
    DyeInfo {
        name: "orange",
        index: 1,
        diffuse_rgb: 0xF9801D,
        firework_rgb: 0xEB8844,
    },
    DyeInfo {
        name: "magenta",
        index: 2,
        diffuse_rgb: 0xC74EBD,
        firework_rgb: 0xC354CD,
    },
    DyeInfo {
        name: "light_blue",
        index: 3,
        diffuse_rgb: 0x3AB3DA,
        firework_rgb: 0x6689D3,
    },
    DyeInfo {
        name: "yellow",
        index: 4,
        diffuse_rgb: 0xFED83D,
        firework_rgb: 0xDECF2A,
    },
    DyeInfo {
        name: "lime",
        index: 5,
        diffuse_rgb: 0x80C71F,
        firework_rgb: 0x41CD34,
    },
    DyeInfo {
        name: "pink",
        index: 6,
        diffuse_rgb: 0xF38BAA,
        firework_rgb: 0xD88198,
    },
    DyeInfo {
        name: "gray",
        index: 7,
        diffuse_rgb: 0x474F52,
        firework_rgb: 0x434343,
    },
    DyeInfo {
        name: "light_gray",
        index: 8,
        diffuse_rgb: 0x9D9D97,
        firework_rgb: 0xABABAB,
    },
    DyeInfo {
        name: "cyan",
        index: 9,
        diffuse_rgb: 0x169C9C,
        firework_rgb: 0x287697,
    },
    DyeInfo {
        name: "purple",
        index: 10,
        diffuse_rgb: 0x8932B8,
        firework_rgb: 0x7B2FBE,
    },
    DyeInfo {
        name: "blue",
        index: 11,
        diffuse_rgb: 0x3C44AA,
        firework_rgb: 0x253192,
    },
    DyeInfo {
        name: "brown",
        index: 12,
        diffuse_rgb: 0x835432,
        firework_rgb: 0x51301A,
    },
    DyeInfo {
        name: "green",
        index: 13,
        diffuse_rgb: 0x5E7C16,
        firework_rgb: 0x3B511A,
    },
    DyeInfo {
        name: "red",
        index: 14,
        diffuse_rgb: 0xB02E26,
        firework_rgb: 0xB3312C,
    },
    DyeInfo {
        name: "black",
        index: 15,
        diffuse_rgb: 0x1D1D21,
        firework_rgb: 0x1E1B1B,
    },
];

fn dye_from_item(item: &Item) -> Option<&'static DyeInfo> {
    let color = item.registry_key.strip_suffix("_dye")?;
    DYES.iter().find(|d| d.name == color)
}

fn banner_color(item: &Item) -> Option<u8> {
    let color = item.registry_key.strip_suffix("_banner")?;
    DYES.iter().find(|d| d.name == color).map(|d| d.index)
}

fn read_varint(bytes: &mut &[u8]) -> Option<u32> {
    let mut n = 0u32;
    for shift in (0..=28).step_by(7) {
        let (&b, tail) = bytes.split_first()?;
        *bytes = tail;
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

fn write_varint(out: &mut Vec<u8>, mut n: u32) {
    while n >= 128 {
        out.push((n as u8) | 128);
        n >>= 7;
    }
    out.push(n as u8);
}

fn set_component(stack: &mut ItemStack, id: i32, bytes: Vec<u8>) {
    stack.patch.added.retain(|(k, _)| *k != id);
    stack.patch.removed.retain(|&k| k != id);
    stack.patch.added.push((id, bytes));
}

fn get_component(stack: &ItemStack, id: i32) -> Option<&[u8]> {
    stack
        .patch
        .added
        .iter()
        .find(|(k, _)| *k == id)
        .map(|(_, v)| v.as_slice())
}

fn is_tagged(tag: &str, item: &Item) -> bool {
    get_tag_values(RegistryKey::Item, tag).is_some_and(|values| values.contains(&item.registry_key))
}

fn banner_layer_count(stack: &ItemStack) -> Option<u32> {
    let Some(mut bytes) = get_component(stack, COMPONENT_BANNER_PATTERNS) else {
        return Some(0);
    };
    read_varint(&mut bytes)
}

fn clone_written_book_payload(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut cur = bytes;
    // title.raw
    let raw_len = read_varint(&mut cur)? as usize;
    if raw_len > 96 || cur.len() < raw_len {
        return None;
    }
    cur = &cur[raw_len..];
    // title.filtered (optional)
    let (&has_filtered, rest) = cur.split_first()?;
    cur = rest;
    if has_filtered != 0 {
        let filt_len = read_varint(&mut cur)? as usize;
        if filt_len > 96 || cur.len() < filt_len {
            return None;
        }
        cur = &cur[filt_len..];
    }
    // author
    let author_len = read_varint(&mut cur)? as usize;
    if author_len > 192 || cur.len() < author_len {
        return None;
    }
    cur = &cur[author_len..];
    // generation (0 = original, 1 = copy of original, 2+ = not cloneable)
    let gen_offset = bytes.len() - cur.len();
    let generation = read_varint(&mut cur)?;
    if generation >= 2 {
        return None;
    }
    let rest_offset = bytes.len() - cur.len();
    let mut out = Vec::with_capacity(bytes.len());
    out.extend_from_slice(&bytes[..gen_offset]);
    write_varint(&mut out, generation + 1);
    out.extend_from_slice(&bytes[rest_offset..]);
    Some(out)
}

fn can_clone_written_book(stack: &ItemStack) -> bool {
    stack.item.id == Item::WRITTEN_BOOK.id
        && get_component(stack, COMPONENT_WRITTEN_BOOK_CONTENT)
            .and_then(clone_written_book_payload)
            .is_some()
}

fn default_remainder(stack: &ItemStack) -> Option<ItemStack> {
    let remainder = match stack.item.registry_key {
        "water_bucket" | "lava_bucket" | "milk_bucket" => Some(Item::BUCKET),
        "honey_bottle" | "potion" => Some(Item::GLASS_BOTTLE),
        _ => None,
    };
    remainder.map(|item| ItemStack::new(1, item))
}

fn push_remainder(overflow: &mut Vec<ItemStack>, rem: ItemStack) {
    if let Some(last) = overflow.last_mut()
        && *last == rem
        && last.item_count < rem.item.components.max_stack_size
    {
        last.item_count += 1;
    } else {
        overflow.push(rem);
    }
}

fn consume_with_remainder(
    slot: &mut Option<ItemStack>,
    remainder: Option<ItemStack>,
    overflow: &mut Vec<ItemStack>,
) {
    let Some(stack) = slot else {
        return;
    };
    if stack.item_count <= 1 {
        *slot = remainder;
    } else {
        stack.item_count -= 1;
        if let Some(rem) = remainder {
            push_remainder(overflow, rem);
        }
    }
}

/// Consume a single ingredient only after its result has a destination.
/// Empty containers stay in the grid when possible. If ingredients are
/// stacked, the caller must deliver the extra containers separately.
pub fn consume_ingredient(slot: &mut Option<ItemStack>, overflow: &mut Vec<ItemStack>) {
    let remainder = slot.as_ref().and_then(default_remainder);
    consume_with_remainder(slot, remainder, overflow);
}

/// Consume all ingredients of a crafting grid (2x2 or 3x3), honoring special
/// crafting remainders such as the original written book in book cloning and
/// the patterned banner in banner duplication.
pub fn consume_crafting_slots(slots: &mut [&mut Option<ItemStack>], overflow: &mut Vec<ItemStack>) {
    let preserve_index = find_preserved_source_slot(slots);
    for (idx, slot) in slots.iter_mut().enumerate() {
        let remainder = if preserve_index == Some(idx) {
            slot.as_ref().map(|s| ItemStack {
                item_count: 1,
                item: s.item.clone(),
                patch: s.patch.clone(),
            })
        } else {
            slot.as_ref().and_then(default_remainder)
        };
        consume_with_remainder(slot, remainder, overflow);
    }
}

fn find_preserved_source_slot(slots: &[&mut Option<ItemStack>]) -> Option<usize> {
    // Book cloning: 1 cloneable written_book + 1..=8 writable_book -> keep written_book
    let mut written_idx: Option<usize> = None;
    let mut writable_count = 0usize;
    let mut book_valid = true;
    // Banner duplication: 1 patterned banner (1..=6 layers) + 1 blank banner of same color -> keep patterned
    let mut banner_idx: [Option<usize>; 2] = [None, None];
    let mut banner_count = 0usize;
    let mut banner_valid = true;

    for (idx, slot) in slots.iter().enumerate() {
        let Some(stack) = slot.as_ref() else {
            continue;
        };
        if stack.item.id == Item::WRITTEN_BOOK.id {
            if written_idx.is_some() || !can_clone_written_book(stack) {
                book_valid = false;
            } else {
                written_idx = Some(idx);
            }
        } else if stack.item.id == Item::WRITABLE_BOOK.id {
            writable_count += 1;
        } else {
            book_valid = false;
        }

        if banner_color(&stack.item).is_some() {
            if banner_count < 2 {
                banner_idx[banner_count] = Some(idx);
                banner_count += 1;
            } else {
                banner_valid = false;
            }
        } else {
            banner_valid = false;
        }
    }

    if book_valid && writable_count > 0 && written_idx.is_some() {
        return written_idx;
    }

    if banner_valid && banner_count == 2 {
        let i0 = banner_idx[0]?;
        let i1 = banner_idx[1]?;
        let s0 = slots[i0].as_ref()?;
        let s1 = slots[i1].as_ref()?;
        if s0.item.id == s1.item.id {
            let l0 = banner_layer_count(s0)?;
            let l1 = banner_layer_count(s1)?;
            if l0 == 0 && (1..=6).contains(&l1) {
                return Some(i1);
            }
            if l1 == 0 && (1..=6).contains(&l0) {
                return Some(i0);
            }
        }
    }

    None
}

/// Returns true when a crafting output preview represents a map-extending recipe
/// (`filled_map` with `map_post_processing = Scale (1)` component 38) that must be
/// finalized via `World::finish_map` before committing the craft.
pub fn is_map_extending(stack: &ItemStack) -> bool {
    stack.item.id == Item::FILLED_MAP.id
        && get_component(stack, COMPONENT_MAP_POST_PROCESSING) == Some(&[1])
}

struct CompiledIngredient {
    ids: Box<[u16]>,
}

impl CompiledIngredient {
    fn from_entry_list(entry_list: &RegistryEntryList) -> Self {
        let mut ids = Vec::new();
        let mut push_tag_type = |tag_type: &TagType| match tag_type {
            TagType::Tag(tag) => {
                if let Some(values) = get_tag_values(RegistryKey::Item, tag) {
                    for key in values {
                        if let Some(item) = Item::from_registry_key(key) {
                            ids.push(item.id);
                        }
                    }
                }
            }
            TagType::Item(name) => {
                if let Some(item) = Item::from_registry_key(name.trim_start_matches("minecraft:")) {
                    ids.push(item.id);
                }
            }
        };

        match entry_list {
            RegistryEntryList::Single(t) => push_tag_type(t),
            RegistryEntryList::Many(list) => {
                for t in list {
                    push_tag_type(t);
                }
            }
        }
        ids.sort_unstable();
        ids.dedup();
        Self {
            ids: ids.into_boxed_slice(),
        }
    }

    #[inline(always)]
    fn matches(&self, item_id: u16) -> bool {
        match self.ids.len() {
            0 => false,
            1 => self.ids[0] == item_id,
            2..=8 => self.ids.contains(&item_id),
            _ => self.ids.binary_search(&item_id).is_ok(),
        }
    }
}

struct CompiledShapedPattern {
    mask: u16,
    slots: [Option<CompiledIngredient>; 9],
}

enum CompiledRecipeKind {
    Shaped(Box<[CompiledShapedPattern]>),
    Shapeless(Box<[CompiledIngredient]>),
}

struct CompiledRecipe {
    kind: CompiledRecipeKind,
    output: ItemStack,
}

static COMPILED_BY_COUNT: LazyLock<[Vec<CompiledRecipe>; 10]> = LazyLock::new(|| {
    let mut by_count: [Vec<CompiledRecipe>; 10] = std::array::from_fn(|_| Vec::new());

    for recipe in RECIPES.iter() {
        let output = match recipe.result() {
            RecipeResult::Single { id, components } => {
                let Some(item) = Item::from_registry_key(id.trim_start_matches("minecraft:"))
                else {
                    continue;
                };
                let mut stack = ItemStack {
                    patch: Default::default(),
                    item,
                    item_count: 1,
                };
                apply_recipe_components(&mut stack, components.as_ref());
                stack
            }
            RecipeResult::Many {
                id,
                count,
                components,
            } => {
                let Some(item) = Item::from_registry_key(id.trim_start_matches("minecraft:"))
                else {
                    continue;
                };
                let mut stack = ItemStack {
                    patch: Default::default(),
                    item,
                    item_count: *count,
                };
                apply_recipe_components(&mut stack, components.as_ref());
                stack
            }
            RecipeResult::Special => continue,
        };

        let patterns = recipe.pattern();
        if recipe.recipe_type.is_shapeless() {
            let ingredients: Vec<CompiledIngredient> = patterns
                .iter()
                .flatten()
                .flatten()
                .flatten()
                .map(CompiledIngredient::from_entry_list)
                .collect();
            let count = ingredients.len();
            if (1..=9).contains(&count) {
                by_count[count].push(CompiledRecipe {
                    kind: CompiledRecipeKind::Shapeless(ingredients.into_boxed_slice()),
                    output,
                });
            }
        } else {
            let mut per_count: [Vec<CompiledShapedPattern>; 10] =
                std::array::from_fn(|_| Vec::new());
            for pattern in patterns {
                let mut mask = 0u16;
                let mut count = 0usize;
                let mut slots: [Option<CompiledIngredient>; 9] = std::array::from_fn(|_| None);
                for (r, row) in pattern.iter().enumerate() {
                    for (c, cell) in row.iter().enumerate() {
                        if let Some(entry_list) = cell {
                            let idx = r * 3 + c;
                            mask |= 1u16 << idx;
                            slots[idx] = Some(CompiledIngredient::from_entry_list(entry_list));
                            count += 1;
                        }
                    }
                }
                if (1..=9).contains(&count) {
                    per_count[count].push(CompiledShapedPattern { mask, slots });
                }
            }
            for (count, pats) in per_count.into_iter().enumerate().skip(1) {
                if !pats.is_empty() {
                    by_count[count].push(CompiledRecipe {
                        kind: CompiledRecipeKind::Shaped(pats.into_boxed_slice()),
                        output: output.clone(),
                    });
                }
            }
        }
    }

    by_count
});

fn shapeless_match_dfs(
    ingredients: &[CompiledIngredient],
    present_ids: &[u16],
    ing_idx: usize,
    used_mask: u16,
    failed_masks: &mut [u64; 8],
) -> bool {
    if ing_idx == ingredients.len() {
        return true;
    }
    let word = (used_mask >> 6) as usize;
    let bit = 1u64 << (used_mask & 63);
    if (failed_masks[word] & bit) != 0 {
        return false;
    }
    let ing = &ingredients[ing_idx];
    for (i, &item_id) in present_ids.iter().enumerate() {
        let mask_bit = 1u16 << i;
        if (used_mask & mask_bit) == 0
            && ing.matches(item_id)
            && shapeless_match_dfs(
                ingredients,
                present_ids,
                ing_idx + 1,
                used_mask | mask_bit,
                failed_masks,
            )
        {
            return true;
        }
    }
    failed_masks[word] |= bit;
    false
}

fn apply_recipe_components(stack: &mut ItemStack, components: Option<&serde_json::Value>) {
    let Some(obj) = components.and_then(|v| v.as_object()) else {
        return;
    };
    if let Some(effects) = obj
        .get("minecraft:suspicious_stew_effects")
        .and_then(|v| v.as_array())
    {
        let mut out = Vec::new();
        let mut valid = Vec::with_capacity(effects.len());
        for entry in effects {
            let Some(name) = entry.get("id").and_then(|v| v.as_str()) else {
                continue;
            };
            let Some(effect) = EffectType::from_name(name.trim_start_matches("minecraft:")) else {
                continue;
            };
            let duration = entry
                .get("duration")
                .and_then(|v| v.as_u64())
                .unwrap_or(160)
                .min(i32::MAX as u64) as u32;
            valid.push((effect as u32, duration));
        }
        if !valid.is_empty() {
            write_varint(&mut out, valid.len() as u32);
            for (id, duration) in valid {
                write_varint(&mut out, id);
                write_varint(&mut out, duration);
            }
            set_component(stack, COMPONENT_SUSPICIOUS_STEW_EFFECTS, out);
        }
    }
}

pub fn check_if_matches_crafting(raw_input: [[Option<&ItemStack>; 3]; 3]) -> Option<ItemStack> {
    let input = flatten_3x3(raw_input);
    let mut input_mask = 0u16;
    let mut input_ids = [0u16; 9];
    let mut present_ids = [0u16; 9];
    let mut count = 0usize;
    for (r, row) in input.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            if let Some(stack) = cell {
                let idx = r * 3 + c;
                let id = stack.item.id;
                input_mask |= 1u16 << idx;
                input_ids[idx] = id;
                present_ids[count] = id;
                count += 1;
            }
        }
    }
    if count == 0 {
        return None;
    }

    let present = &present_ids[..count];
    for recipe in &COMPILED_BY_COUNT[count] {
        let matched = match &recipe.kind {
            CompiledRecipeKind::Shaped(patterns) => patterns.iter().any(|pat| {
                if pat.mask != input_mask {
                    return false;
                }
                let mut bits = pat.mask;
                while bits != 0 {
                    let idx = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let Some(ing) = &pat.slots[idx] else {
                        return false;
                    };
                    if !ing.matches(input_ids[idx]) {
                        return false;
                    }
                }
                true
            }),
            CompiledRecipeKind::Shapeless(ingredients) => {
                if ingredients.len() == 1 {
                    ingredients[0].matches(present[0])
                } else {
                    let mut failed = [0u64; 8];
                    shapeless_match_dfs(ingredients, present, 0, 0, &mut failed)
                }
            }
        };
        if matched {
            return Some(recipe.output.clone());
        }
    }

    match_special_crafting(raw_input)
}

fn match_special_crafting(grid: [[Option<&ItemStack>; 3]; 3]) -> Option<ItemStack> {
    let empty = ItemStack::new(0, Item::AIR);
    let mut items: [&ItemStack; 9] = [&empty; 9];
    let mut count = 0usize;
    for stack in grid.into_iter().flatten().flatten() {
        items[count] = stack;
        count += 1;
    }
    if count < 2 {
        return None;
    }
    let present = &items[..count];

    if count == 2 {
        if let Some(out) = try_transmute(present[0], present[1]) {
            return Some(out);
        }
        if let Some(out) = try_shield_decoration(present[0], present[1]) {
            return Some(out);
        }
        if let Some(out) = try_banner_duplicate(present[0], present[1]) {
            return Some(out);
        }
        if let Some(out) = try_repair_item(present[0], present[1]) {
            return Some(out);
        }
    }

    if count == 4
        && let Some(out) = try_decorated_pot(grid)
    {
        return Some(out);
    }

    if count == 9 {
        if let Some(out) = try_tipped_arrow(grid) {
            return Some(out);
        }
        if let Some(out) = try_map_extending(grid) {
            return Some(out);
        }
    }

    if let Some(out) = try_armor_dye(present) {
        return Some(out);
    }
    if let Some(out) = try_firework_rocket(present) {
        return Some(out);
    }
    if let Some(out) = try_firework_star(present) {
        return Some(out);
    }
    if let Some(out) = try_firework_star_fade(present) {
        return Some(out);
    }
    if let Some(out) = try_book_cloning(present) {
        return Some(out);
    }
    if let Some(out) = try_map_cloning(present) {
        return Some(out);
    }

    None
}

fn try_transmute(a: &ItemStack, b: &ItemStack) -> Option<ItemStack> {
    let (target, dye) = if let Some(d) = dye_from_item(&b.item) {
        (a, d)
    } else if let Some(d) = dye_from_item(&a.item) {
        (b, d)
    } else {
        return None;
    };

    let suffix = if is_tagged("minecraft:shulker_boxes", &target.item) {
        "shulker_box"
    } else if is_tagged("minecraft:bundles", &target.item) {
        "bundle"
    } else {
        return None;
    };

    let result_key = format!("{}_{suffix}", dye.name);
    let result_item = Item::from_registry_key(&result_key)?;
    if target.item.id == result_item.id {
        return None;
    }

    Some(ItemStack {
        item_count: 1,
        item: result_item,
        patch: target.patch.clone(),
    })
}

fn try_armor_dye(present: &[&ItemStack]) -> Option<ItemStack> {
    let mut armor: Option<&ItemStack> = None;
    let mut dyes: [&DyeInfo; 8] = [&DYES[0]; 8];
    let mut dye_count = 0usize;

    for &stack in present {
        if is_tagged("minecraft:dyeable", &stack.item) {
            if armor.is_some() {
                return None;
            }
            armor = Some(stack);
        } else if let Some(dye) = dye_from_item(&stack.item) {
            if dye_count >= 8 {
                return None;
            }
            dyes[dye_count] = dye;
            dye_count += 1;
        } else {
            return None;
        }
    }

    let armor = armor?;
    if dye_count == 0 {
        return None;
    }

    let mut r_sum = 0u32;
    let mut g_sum = 0u32;
    let mut b_sum = 0u32;
    let mut max_sum = 0u32;
    let mut count = 0u32;
    let mut show_tooltip = 1u8;

    if let Some(bytes) = get_component(armor, COMPONENT_DYED_COLOR)
        && bytes.len() == 5
    {
        let rgb = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let r = (rgb >> 16) & 0xFF;
        let g = (rgb >> 8) & 0xFF;
        let b = rgb & 0xFF;
        max_sum += r.max(g).max(b);
        r_sum += r;
        g_sum += g;
        b_sum += b;
        count += 1;
        show_tooltip = u8::from(bytes[4] != 0);
    }

    for dye in &dyes[..dye_count] {
        let r = (dye.diffuse_rgb >> 16) & 0xFF;
        let g = (dye.diffuse_rgb >> 8) & 0xFF;
        let b = dye.diffuse_rgb & 0xFF;
        max_sum += r.max(g).max(b);
        r_sum += r;
        g_sum += g;
        b_sum += b;
        count += 1;
    }

    let avg_r = r_sum / count;
    let avg_g = g_sum / count;
    let avg_b = b_sum / count;
    let avg_max = max_sum as f32 / count as f32;
    let max_channel = avg_r.max(avg_g).max(avg_b) as f32;
    let (final_r, final_g, final_b) = if max_channel > 0.0 {
        let scale = avg_max / max_channel;
        (
            ((avg_r as f32 * scale) as u32).min(255),
            ((avg_g as f32 * scale) as u32).min(255),
            ((avg_b as f32 * scale) as u32).min(255),
        )
    } else {
        (0, 0, 0)
    };
    let final_rgb = ((final_r << 16) | (final_g << 8) | final_b) as i32;

    let mut payload = Vec::with_capacity(5);
    payload.extend_from_slice(&final_rgb.to_be_bytes());
    payload.push(show_tooltip);

    let mut out = armor.clone();
    out.item_count = 1;
    set_component(&mut out, COMPONENT_DYED_COLOR, payload);
    Some(out)
}

struct FireworkExplosionData {
    shape: u32,
    colors: Vec<i32>,
    fade_colors: Vec<i32>,
    has_trail: bool,
    has_twinkle: bool,
}

fn decode_firework_explosion(mut bytes: &[u8]) -> Option<FireworkExplosionData> {
    let shape = read_varint(&mut bytes)?;
    if shape > 4 {
        return None;
    }
    let color_len = read_varint(&mut bytes)? as usize;
    if color_len > 256 || bytes.len() < color_len * 4 {
        return None;
    }
    let mut colors = Vec::with_capacity(color_len);
    for chunk in bytes[..color_len * 4].chunks_exact(4) {
        colors.push(i32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    bytes = &bytes[color_len * 4..];

    let fade_len = read_varint(&mut bytes)? as usize;
    if fade_len > 256 || bytes.len() < fade_len * 4 + 2 {
        return None;
    }
    let mut fade_colors = Vec::with_capacity(fade_len);
    for chunk in bytes[..fade_len * 4].chunks_exact(4) {
        fade_colors.push(i32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    bytes = &bytes[fade_len * 4..];

    if bytes.len() != 2 {
        return None;
    }
    Some(FireworkExplosionData {
        shape,
        colors,
        fade_colors,
        has_trail: bytes[0] != 0,
        has_twinkle: bytes[1] != 0,
    })
}

fn encode_firework_explosion(data: &FireworkExplosionData, out: &mut Vec<u8>) {
    write_varint(out, data.shape);
    write_varint(out, data.colors.len() as u32);
    for &c in &data.colors {
        out.extend_from_slice(&c.to_be_bytes());
    }
    write_varint(out, data.fade_colors.len() as u32);
    for &c in &data.fade_colors {
        out.extend_from_slice(&c.to_be_bytes());
    }
    out.push(u8::from(data.has_trail));
    out.push(u8::from(data.has_twinkle));
}

fn try_firework_star(present: &[&ItemStack]) -> Option<ItemStack> {
    let mut has_gunpowder = false;
    let mut shape: Option<u32> = None;
    let mut has_trail = false;
    let mut has_twinkle = false;
    let mut colors = Vec::new();

    for &stack in present {
        if stack.item.id == Item::GUNPOWDER.id {
            if has_gunpowder {
                return None;
            }
            has_gunpowder = true;
        } else if stack.item.id == Item::DIAMOND.id {
            if has_trail {
                return None;
            }
            has_trail = true;
        } else if stack.item.id == Item::GLOWSTONE_DUST.id {
            if has_twinkle {
                return None;
            }
            has_twinkle = true;
        } else if let Some(dye) = dye_from_item(&stack.item) {
            colors.push(dye.firework_rgb);
        } else {
            let next_shape = match stack.item.registry_key {
                "fire_charge" => 1,
                "gold_nugget" => 2,
                "skeleton_skull"
                | "wither_skeleton_skull"
                | "player_head"
                | "zombie_head"
                | "creeper_head"
                | "dragon_head"
                | "piglin_head" => 3,
                "feather" => 4,
                _ => return None,
            };
            if shape.is_some() {
                return None;
            }
            shape = Some(next_shape);
        }
    }

    if !has_gunpowder || colors.is_empty() {
        return None;
    }

    let data = FireworkExplosionData {
        shape: shape.unwrap_or(0),
        colors,
        fade_colors: Vec::new(),
        has_trail,
        has_twinkle,
    };
    let mut payload = Vec::new();
    encode_firework_explosion(&data, &mut payload);

    let mut out = ItemStack::new(1, Item::FIREWORK_STAR);
    set_component(&mut out, COMPONENT_FIREWORK_EXPLOSION, payload);
    Some(out)
}

fn try_firework_star_fade(present: &[&ItemStack]) -> Option<ItemStack> {
    let mut star: Option<&ItemStack> = None;
    let mut fade_colors = Vec::new();

    for &stack in present {
        if stack.item.id == Item::FIREWORK_STAR.id {
            if star.is_some() {
                return None;
            }
            star = Some(stack);
        } else if let Some(dye) = dye_from_item(&stack.item) {
            fade_colors.push(dye.firework_rgb);
        } else {
            return None;
        }
    }

    let star = star?;
    if fade_colors.is_empty() {
        return None;
    }

    let mut data = match get_component(star, COMPONENT_FIREWORK_EXPLOSION) {
        Some(bytes) => decode_firework_explosion(bytes)?,
        None => FireworkExplosionData {
            shape: 0,
            colors: Vec::new(),
            fade_colors: Vec::new(),
            has_trail: false,
            has_twinkle: false,
        },
    };
    data.fade_colors = fade_colors;

    let mut payload = Vec::new();
    encode_firework_explosion(&data, &mut payload);

    let mut out = star.clone();
    out.item_count = 1;
    set_component(&mut out, COMPONENT_FIREWORK_EXPLOSION, payload);
    Some(out)
}

fn try_firework_rocket(present: &[&ItemStack]) -> Option<ItemStack> {
    let mut has_paper = false;
    let mut gunpowder = 0u32;
    let mut explosions = Vec::new();

    for &stack in present {
        if stack.item.id == Item::PAPER.id {
            if has_paper {
                return None;
            }
            has_paper = true;
        } else if stack.item.id == Item::GUNPOWDER.id {
            gunpowder += 1;
            if gunpowder > 3 {
                return None;
            }
        } else if stack.item.id == Item::FIREWORK_STAR.id {
            if let Some(bytes) = get_component(stack, COMPONENT_FIREWORK_EXPLOSION) {
                // Validate star payload before embedding into the rocket's fireworks list.
                let parsed = decode_firework_explosion(bytes)?;
                explosions.push(parsed);
            }
        } else {
            return None;
        }
    }

    if !has_paper || gunpowder == 0 {
        return None;
    }

    let mut payload = Vec::new();
    write_varint(&mut payload, gunpowder);
    write_varint(&mut payload, explosions.len() as u32);
    for exp in &explosions {
        encode_firework_explosion(exp, &mut payload);
    }

    let mut out = ItemStack::new(3, Item::FIREWORK_ROCKET);
    set_component(&mut out, COMPONENT_FIREWORKS, payload);
    Some(out)
}

fn try_tipped_arrow(grid: [[Option<&ItemStack>; 3]; 3]) -> Option<ItemStack> {
    let center = grid[1][1]?;
    if center.item.id != Item::LINGERING_POTION.id {
        return None;
    }
    for (r, row) in grid.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            if r == 1 && c == 1 {
                continue;
            }
            if (*cell)?.item.id != Item::ARROW.id {
                return None;
            }
        }
    }

    let mut out = ItemStack::new(8, Item::TIPPED_ARROW);
    if let Some(potion_bytes) = get_component(center, COMPONENT_POTION_CONTENTS) {
        set_component(&mut out, COMPONENT_POTION_CONTENTS, potion_bytes.to_vec());
    }
    Some(out)
}

fn try_shield_decoration(a: &ItemStack, b: &ItemStack) -> Option<ItemStack> {
    let (shield, banner) = if a.item.id == Item::SHIELD.id && banner_color(&b.item).is_some() {
        (a, b)
    } else if b.item.id == Item::SHIELD.id && banner_color(&a.item).is_some() {
        (b, a)
    } else {
        return None;
    };

    if banner_layer_count(shield)? > 0 || get_component(shield, COMPONENT_BASE_COLOR).is_some() {
        return None;
    }

    let base = banner_color(&banner.item)?;
    let mut out = shield.clone();
    out.item_count = 1;
    if let Some(patterns) = get_component(banner, COMPONENT_BANNER_PATTERNS)
        && banner_layer_count(banner).unwrap_or(0) > 0
    {
        set_component(&mut out, COMPONENT_BANNER_PATTERNS, patterns.to_vec());
    }
    set_component(&mut out, COMPONENT_BASE_COLOR, vec![base]);
    Some(out)
}

fn try_decorated_pot(grid: [[Option<&ItemStack>; 3]; 3]) -> Option<ItemStack> {
    if grid[0][0].is_some()
        || grid[0][2].is_some()
        || grid[1][1].is_some()
        || grid[2][0].is_some()
        || grid[2][2].is_some()
    {
        return None;
    }
    let slots = [grid[0][1]?, grid[1][0]?, grid[1][2]?, grid[2][1]?];
    for s in slots {
        if !is_tagged("minecraft:decorated_pot_ingredients", &s.item) {
            return None;
        }
    }

    let mut out = ItemStack::new(1, Item::DECORATED_POT);
    if slots.iter().any(|s| s.item.id != Item::BRICK.id) {
        let mut payload = Vec::with_capacity(10);
        write_varint(&mut payload, 4);
        for s in slots {
            write_varint(&mut payload, u32::from(s.item.id));
        }
        set_component(&mut out, COMPONENT_POT_DECORATIONS, payload);
    }
    Some(out)
}

fn try_banner_duplicate(a: &ItemStack, b: &ItemStack) -> Option<ItemStack> {
    if a.item.id != b.item.id || banner_color(&a.item).is_none() {
        return None;
    }
    let la = banner_layer_count(a)?;
    let lb = banner_layer_count(b)?;
    let source = if la == 0 && (1..=6).contains(&lb) {
        b
    } else if lb == 0 && (1..=6).contains(&la) {
        a
    } else {
        return None;
    };

    let mut out = source.clone();
    out.item_count = 1;
    Some(out)
}

fn try_book_cloning(present: &[&ItemStack]) -> Option<ItemStack> {
    let mut written: Option<&ItemStack> = None;
    let mut writable_count = 0u8;

    for &stack in present {
        if stack.item.id == Item::WRITTEN_BOOK.id {
            if written.is_some() {
                return None;
            }
            written = Some(stack);
        } else if stack.item.id == Item::WRITABLE_BOOK.id {
            writable_count = writable_count.saturating_add(1);
        } else {
            return None;
        }
    }

    let written = written?;
    if writable_count == 0 {
        return None;
    }
    let content = get_component(written, COMPONENT_WRITTEN_BOOK_CONTENT)?;
    let next_content = clone_written_book_payload(content)?;

    let mut out = written.clone();
    out.item_count = writable_count.min(out.item.components.max_stack_size);
    set_component(&mut out, COMPONENT_WRITTEN_BOOK_CONTENT, next_content);
    Some(out)
}

fn read_damage(stack: &ItemStack) -> u32 {
    get_component(stack, COMPONENT_DAMAGE)
        .and_then(|mut b| read_varint(&mut b))
        .unwrap_or(0)
}

fn is_damageable(stack: &ItemStack) -> Option<u32> {
    if stack.item.components.max_stack_size != 1 {
        return None;
    }
    if get_component(stack, COMPONENT_UNBREAKABLE).is_some()
        || stack.patch.removed.contains(&COMPONENT_MAX_DAMAGE)
    {
        return None;
    }
    stack
        .item
        .components
        .max_damage
        .filter(|&d| d > 0)
        .map(u32::from)
}

fn collect_curses(stack: &ItemStack, out: &mut BTreeMap<usize, u8>) {
    let Some(mut bytes) = get_component(stack, COMPONENT_ENCHANTMENTS) else {
        return;
    };
    let Some(count) = read_varint(&mut bytes) else {
        return;
    };
    let curses = get_tag_values(RegistryKey::Enchantment, "minecraft:curse").unwrap_or(&[]);
    for _ in 0..count.min(256) {
        let (Some(id), Some(lvl)) = (read_varint(&mut bytes), read_varint(&mut bytes)) else {
            break;
        };
        let id = id as usize;
        if lvl == 0 || lvl > 255 {
            continue;
        }
        let Some((name, _)) = SYNCED_REGISTRIES.enchantment.get_index(id) else {
            continue;
        };
        if curses.contains(&name.as_str()) {
            let entry = out.entry(id).or_insert(0);
            *entry = (*entry).max(lvl as u8);
        }
    }
}

fn try_repair_item(a: &ItemStack, b: &ItemStack) -> Option<ItemStack> {
    if a.item.id != b.item.id {
        return None;
    }
    let max_a = is_damageable(a)?;
    let max_b = is_damageable(b)?;
    let max = max_a.min(max_b);
    let rem_a = max.saturating_sub(read_damage(a));
    let rem_b = max.saturating_sub(read_damage(b));
    let bonus = max * 5 / 100;
    let new_damage = max.saturating_sub(rem_a.saturating_add(rem_b).saturating_add(bonus));

    let mut out = ItemStack::new(1, a.item.clone());
    if new_damage > 0 {
        let mut dmg = Vec::with_capacity(5);
        write_varint(&mut dmg, new_damage);
        set_component(&mut out, COMPONENT_DAMAGE, dmg);
    }

    let mut curses = BTreeMap::new();
    collect_curses(a, &mut curses);
    collect_curses(b, &mut curses);
    if !curses.is_empty() {
        let mut ench = Vec::new();
        write_varint(&mut ench, curses.len() as u32);
        for (id, lvl) in curses {
            write_varint(&mut ench, id as u32);
            write_varint(&mut ench, u32::from(lvl));
        }
        ench.push(1);
        set_component(&mut out, COMPONENT_ENCHANTMENTS, ench);
    }
    Some(out)
}

fn try_map_cloning(present: &[&ItemStack]) -> Option<ItemStack> {
    let mut filled: Option<&ItemStack> = None;
    let mut empty_maps = 0u8;

    for &stack in present {
        if stack.item.id == Item::FILLED_MAP.id {
            if filled.is_some() || get_component(stack, COMPONENT_MAP_ID).is_none() {
                return None;
            }
            filled = Some(stack);
        } else if stack.item.id == Item::MAP.id {
            empty_maps = empty_maps.saturating_add(1);
        } else {
            return None;
        }
    }

    let filled = filled?;
    if empty_maps == 0 {
        return None;
    }

    let mut out = filled.clone();
    out.item_count = empty_maps
        .saturating_add(1)
        .min(out.item.components.max_stack_size);
    Some(out)
}

fn try_map_extending(grid: [[Option<&ItemStack>; 3]; 3]) -> Option<ItemStack> {
    let center = grid[1][1]?;
    if center.item.id != Item::FILLED_MAP.id || get_component(center, COMPONENT_MAP_ID).is_none() {
        return None;
    }
    for (r, row) in grid.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            if r == 1 && c == 1 {
                continue;
            }
            if (*cell)?.item.id != Item::PAPER.id {
                return None;
            }
        }
    }

    let mut out = center.clone();
    out.item_count = 1;
    set_component(&mut out, COMPONENT_MAP_POST_PROCESSING, vec![1]);
    Some(out)
}
