use pumpkin_data::{
    item::Item,
    tag::{RegistryKey, get_tag_values},
};
use pumpkin_registry::{RECIPES, RecipeResult, flatten_3x3};
use pumpkin_util::registry::{RegistryEntryList, TagType};
use pumpkin_world::item::ItemStack;
use rayon::prelude::*;

#[inline(always)]
fn check_ingredient_type(ingredient_type: &TagType, input: &ItemStack) -> bool {
    match ingredient_type {
        TagType::Tag(tag) => get_tag_values(RegistryKey::Item, tag)
            .is_some_and(|values| values.contains(&input.item.registry_key)),
        TagType::Item(item) => item.trim_start_matches("minecraft:") == input.item.registry_key,
    }
}

pub fn check_if_matches_crafting(input: [[Option<&ItemStack>; 3]; 3]) -> Option<ItemStack> {
    let input = flatten_3x3(input);
    RECIPES
        .par_iter()
        .find_any(|recipe| {
            let patterns = recipe.pattern();
            if patterns
                .iter()
                .flatten()
                .flatten()
                .all(|slot| slot.is_none())
            {
                false
            } else if recipe.recipe_type.is_shapeless() {
                shapeless_crafting_match(input, recipe.pattern())
            } else {
                patterns.par_iter().any(|pattern| {
                    pattern.iter().enumerate().all(|(i, row)| {
                        row.iter()
                            .enumerate()
                            .all(|(j, item)| match (item, input[i][j]) {
                                (Some(item), Some(input)) => ingredient_slot_check(item, input),
                                (None, None) => true,
                                (Some(_), None) | (None, Some(_)) => false,
                            })
                    })
                })
            }
        })
        .and_then(|recipe| match recipe.result() {
            RecipeResult::Single { id, .. } => Some(ItemStack {
                patch: Default::default(),
                item: Item::from_registry_key(id.trim_start_matches("minecraft:"))?,
                item_count: 1,
            }),
            RecipeResult::Many { id, count, .. } => Some(ItemStack {
                patch: Default::default(),
                item: Item::from_registry_key(id.trim_start_matches("minecraft:"))?,
                item_count: *count,
            }),
            RecipeResult::Special => None,
        })
}

fn ingredient_slot_check(recipe_item: &RegistryEntryList, input: &ItemStack) -> bool {
    match recipe_item {
        RegistryEntryList::Single(ingredient) => check_ingredient_type(ingredient, input),
        RegistryEntryList::Many(ingredients) => ingredients
            .iter()
            .any(|ingredient| check_ingredient_type(ingredient, input)),
    }
}
fn shapeless_crafting_match(
    input: [[Option<&ItemStack>; 3]; 3],
    pattern: &[[[Option<RegistryEntryList>; 3]; 3]],
) -> bool {
    let mut pattern: Vec<RegistryEntryList> = pattern
        .iter()
        .flatten()
        .flatten()
        .flatten()
        .cloned()
        .collect();
    for item in input.into_iter().flatten().flatten() {
        if let Some(index) = pattern.iter().enumerate().find_map(|(i, recipe_item)| {
            if ingredient_slot_check(recipe_item, item) {
                Some(i)
            } else {
                None
            }
        }) {
            pattern.remove(index);
        } else {
            return false;
        }
    }
    pattern.is_empty()
}
