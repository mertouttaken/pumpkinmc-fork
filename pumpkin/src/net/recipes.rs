use super::menus::{string, var};
use crate::{entity::player::Player, server::Server};
use pumpkin_data::{
    item::Item,
    screen::WindowType,
    tag::{RegistryKey, get_tag_values},
};
use pumpkin_inventory::Container;
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_protocol::{client::play::inventory::*, codec::var_int::VarInt};
use pumpkin_registry::{RECIPES, Recipe, RecipeResult};
use pumpkin_util::registry::TagType;
use pumpkin_world::item::ItemStack;
use std::{collections::BTreeMap, sync::LazyLock};

struct Display {
    width: usize,
    height: usize,
    shapeless: bool,
    inputs: Vec<Vec<u16>>,
    wire: Vec<u8>,
    result: ItemStack,
}
fn item(name: &str) -> Option<Item> {
    Item::from_registry_key(name.trim_start_matches("minecraft:"))
}
fn display(recipe: &Recipe) -> Option<Display> {
    if !recipe.implemented() {
        return None;
    }
    let count = match recipe.result() {
        RecipeResult::Many {
            count,
            components: None,
            ..
        } => *count,
        RecipeResult::Single {
            components: None, ..
        } => 1,
        _ => return None,
    };
    let result = ItemStack::new(count, item(recipe.result().id())?);
    let shapeless = recipe.recipe_type.is_shapeless();
    let pattern = recipe.pattern().first()?;
    let mut width = 0;
    let mut height = 0;
    for (i, entry) in pattern.iter().flatten().enumerate() {
        if entry.is_some() {
            width = width.max(i % 3 + 1);
            height = height.max(i / 3 + 1);
        }
    }
    if width == 0 {
        return None;
    }
    let mut inputs = Vec::new();
    for row in pattern.iter().take(height) {
        for entry in row.iter().take(width) {
            let mut ids = Vec::new();
            if let Some(entry) = entry {
                for value in entry.get_values() {
                    match value {
                        TagType::Item(name) => ids.push(item(&name)?.id),
                        TagType::Tag(tag) => ids.extend(
                            get_tag_values(RegistryKey::Item, &tag)?
                                .iter()
                                .filter_map(|n| item(n).map(|i| i.id)),
                        ),
                    }
                }
                ids.sort_unstable();
                ids.dedup();
                if ids.is_empty() {
                    return None;
                }
            } else if shapeless {
                continue;
            }
            inputs.push(ids);
        }
    }
    let mut wire = vec![u8::from(!shapeless)];
    if !shapeless {
        var(&mut wire, width);
        var(&mut wire, height);
    }
    var(&mut wire, inputs.len());
    for ids in &inputs {
        if ids.is_empty() {
            wire.push(0);
            continue;
        }
        if ids.len() > 1 {
            wire.push(7);
            var(&mut wire, ids.len());
        }
        for &id in ids {
            wire.push(2);
            var(&mut wire, id as usize);
        }
    }
    wire.push(3);
    var(&mut wire, count.into());
    var(&mut wire, result.item.id.into());
    wire.extend([0, 0, 2]);
    var(&mut wire, Item::CRAFTING_TABLE.id.into());
    Some(Display {
        width,
        height,
        shapeless,
        inputs,
        wire,
        result,
    })
}
pub(super) static DATA: LazyLock<Vec<serde_json::Value>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../assets/recipes.json")).expect("bundled recipes")
});
static BOOK: LazyLock<BTreeMap<i32, Display>> = LazyLock::new(|| {
    RECIPES
        .iter()
        .enumerate()
        .filter_map(|(i, r)| display(r).map(|d| (i as i32, d)))
        .collect()
});

impl Display {
    fn entry(&self, id: i32, seen: bool, data: &mut Vec<u8>) {
        var(data, id as usize);
        data.extend_from_slice(&self.wire);
        // No group, category, requirements present. A direct holder set encodes size + 1.
        let category = match DATA[id as usize]["category"].as_str() {
            Some("building") => 0,
            Some("redstone") => 1,
            Some("equipment") => 2,
            _ => 3,
        };
        data.extend([0, category, 1]);
        var(data, self.inputs.iter().filter(|v| !v.is_empty()).count());
        for ids in self.inputs.iter().filter(|v| !v.is_empty()) {
            var(data, ids.len() + 1);
            for &id in ids {
                var(data, id as usize);
            }
        }
        data.push(if seen { 0 } else { 2 });
    }
    fn arrange(
        &self,
        items: &mut [Option<ItemStack>],
        grid: &mut [Option<ItemStack>],
        side: usize,
        n: u8,
    ) -> bool {
        if self.shapeless {
            if self.inputs.len() > side * side {
                return false;
            }
        } else if self.width > side || self.height > side {
            return false;
        }
        let mut order = (0..self.inputs.len()).collect::<Vec<_>>();
        order.sort_by_key(|&i| self.inputs[i].len());
        for i in order {
            let choices = &self.inputs[i];
            if choices.is_empty() {
                continue;
            }
            let index = if self.shapeless {
                i
            } else {
                (i / self.width) * side + i % self.width
            };
            let Some(stack) = items
                .iter()
                .flatten()
                .find(|s| {
                    choices.contains(&s.item.id)
                        && s.patch == Default::default()
                        && n <= s.item.components.max_stack_size
                        && items
                            .iter()
                            .flatten()
                            .filter(|other| *other == *s)
                            .map(|v| usize::from(v.item_count))
                            .sum::<usize>()
                            >= usize::from(n)
                })
                .cloned()
            else {
                return false;
            };
            let mut need = n;
            for entry in items.iter_mut() {
                if let Some(source) = entry
                    && source == &stack
                {
                    let take = need.min(source.item_count);
                    need -= take;
                    source.item_count -= take;
                    if source.item_count == 0 {
                        *entry = None;
                    }
                    if need == 0 {
                        break;
                    }
                }
            }
            grid[index] = Some(ItemStack {
                item_count: n,
                ..stack
            });
        }
        let check = std::array::from_fn(|y| {
            std::array::from_fn(|x| {
                if x < side && y < side {
                    grid[y * side + x].as_ref()
                } else {
                    None
                }
            })
        });
        pumpkin_inventory::crafting::check_if_matches_crafting(check)
            .is_some_and(|s| s == self.result && s.item_count == self.result.item_count)
    }
}

// Work on a snapshot so a full inventory or missing ingredient never consumes input.
pub(super) fn insert(items: &mut [Option<ItemStack>], mut stack: ItemStack) -> bool {
    move_into(items, &mut stack);
    stack.item_count == 0
}
pub(crate) fn move_into(items: &mut [Option<ItemStack>], stack: &mut ItemStack) {
    for dest in items.iter_mut().flatten() {
        if dest != stack {
            continue;
        }
        let n = stack
            .item
            .components
            .max_stack_size
            .saturating_sub(dest.item_count)
            .min(stack.item_count);
        dest.item_count += n;
        stack.item_count -= n;
        if stack.item_count == 0 {
            return;
        }
    }
    if let Some(dest) = items.iter_mut().find(|s| s.is_none()) {
        *dest = Some(stack.clone());
        stack.item_count = 0;
    }
}
impl Player {
    pub(crate) async fn save_recipe_book(&self, nbt: &mut NbtCompound) {
        let mut flags = 0;
        for (i, &(open, filter)) in self.recipe_settings.lock().await.iter().enumerate() {
            flags |= (i32::from(open) | (i32::from(filter) << 1)) << (2 * i);
        }
        nbt.put_int("PumpkinBookSettings", flags);
        for (name, set) in [
            ("PumpkinSeen", &self.menus.seen),
            ("PumpkinHidden", &self.menus.hidden),
        ] {
            let mut ids = set.lock().await.iter().copied().collect::<Vec<_>>();
            ids.sort_unstable();
            nbt.put(name, NbtTag::IntArray(ids.into_boxed_slice()));
        }
    }
    pub(crate) async fn load_recipe_book(&self, nbt: &NbtCompound) {
        let flags = nbt.get_int("PumpkinBookSettings").unwrap_or_default();
        *self.recipe_settings.lock().await =
            std::array::from_fn(|i| (flags & (1 << (2 * i)) != 0, flags & (2 << (2 * i)) != 0));
        for (name, set) in [
            ("PumpkinSeen", &self.menus.seen),
            ("PumpkinHidden", &self.menus.hidden),
        ] {
            if let Some(ids) = nbt.get_int_array(name) {
                set.lock()
                    .await
                    .extend(ids.iter().copied().filter(|id| BOOK.contains_key(id)));
            }
        }
    }
    pub(crate) async fn mark_recipe_seen(&self, id: i32) -> bool {
        BOOK.contains_key(&id)
            && !self.recipe_locked(id).await
            && !self.menus.hidden.lock().await.contains(&id)
            && self.menus.seen.lock().await.insert(id)
    }
    pub(crate) async fn send_recipe_settings(&self) {
        let books = *self.recipe_settings.lock().await;
        self.client.enqueue_packet(&CBookSettings { books }).await;
    }
    pub(super) async fn send_new_recipes(&self, ids: &[i32]) {
        let mut entries = Vec::new();
        let mut count = 0;
        {
            let hidden = self.menus.hidden.lock().await;
            let seen = self.menus.seen.lock().await;
            for &id in ids {
                if !hidden.contains(&id)
                    && let Some(recipe) = BOOK.get(&id)
                {
                    recipe.entry(id, seen.contains(&id), &mut entries);
                    count += 1;
                }
            }
        }
        if count > 0 {
            self.client
                .enqueue_packet(&CRecipes {
                    count: VarInt(count),
                    entries: &entries,
                    replace: false,
                })
                .await;
        }
    }
    pub(crate) async fn send_recipe_book(&self) {
        let mut sets = Vec::new();
        for (key, kind) in [
            ("furnace", "smelting"),
            ("blast_furnace", "blasting"),
            ("smoker", "smoking"),
            ("campfire", "campfire_cooking"),
        ] {
            string(&mut sets, &format!("minecraft:{key}_input"));
            let inputs = &COOKING[kind];
            var(&mut sets, inputs.len());
            for &id in inputs.keys() {
                var(&mut sets, id.into());
            }
        }
        self.client
            .enqueue_packet(&CRecipeInputs {
                count: VarInt(4),
                sets: &sets,
                stonecutting: super::cutting::CUTS.len().into(),
                cuts: &super::cutting::WIRE,
            })
            .await;
        self.send_recipe_settings().await;
        let locked = self.locked_recipes().await;
        let mut entries = Vec::new();
        let mut count = 0;
        {
            let hidden = self.menus.hidden.lock().await;
            let seen = self.menus.seen.lock().await;
            for (&id, recipe) in BOOK.iter() {
                if !hidden.contains(&id) && !locked.contains(&id) {
                    recipe.entry(id, seen.contains(&id), &mut entries);
                    count += 1;
                }
            }
        }
        self.client
            .enqueue_packet(&CRecipes {
                count: VarInt(count),
                entries: &entries,
                replace: true,
            })
            .await;
    }
    /// Change a single player's recipe access from a native plugin.
    pub async fn set_recipe_visible(&self, id: i32, visible: bool) -> bool {
        let Some(recipe) = BOOK.get(&id) else {
            return false;
        };
        if visible {
            let was_locked = self.recipe_locked(id).await;
            let was_hidden = self.menus.hidden.lock().await.remove(&id);
            if was_locked {
                self.unlock_recipe_criterion(id).await;
                return !self.recipe_locked(id).await;
            }
            if !was_hidden {
                return false;
            }
            let mut entries = Vec::new();
            recipe.entry(id, self.menus.seen.lock().await.contains(&id), &mut entries);
            self.client
                .enqueue_packet(&CRecipes {
                    count: VarInt(1),
                    entries: &entries,
                    replace: false,
                })
                .await;
        } else {
            if !self.menus.hidden.lock().await.insert(id) {
                return false;
            }
            self.client
                .enqueue_packet(&CForgetRecipe {
                    count: VarInt(1),
                    id: VarInt(id),
                })
                .await;
        }
        true
    }
    pub(super) async fn place_recipe(&self, _server: &Server, id: i32, all: bool) {
        let Some(recipe) = BOOK.get(&id) else {
            return;
        };
        if self.recipe_locked(id).await || self.menus.hidden.lock().await.contains(&id) {
            return;
        }
        let window = self.window_id().await;
        let mut menu = if let Some(id) = self.open_container.load() {
            loop {
                let Some(storage) = self
                    .world()
                    .await
                    .try_get_container(self.entity_id(), id)
                    .await
                else {
                    return;
                };
                let locked = storage.clone().lock_owned().await;
                let menu_world = self.world().await;
                let Ok(views) = menu_world.open_containers.try_read() else {
                    drop(locked);
                    continue;
                };
                let Some(view) = views.get(&id) else {
                    return;
                };
                if self.open_container.load() != Some(id)
                    || !view
                        .try_open(self.entity_id())
                        .is_some_and(|active| std::sync::Arc::ptr_eq(&storage, active))
                {
                    return;
                }
                break Some(locked);
            }
        } else if window == 0 {
            None
        } else {
            return;
        };
        if menu
            .as_ref()
            .is_some_and(|m| *m.window_type() != WindowType::Crafting)
        {
            return;
        }
        let side = if menu.is_some() { 3 } else { 2 };
        let mut inv = self.inventory.lock().await;
        if menu.is_none() && self.open_container.load().is_some() {
            return;
        }
        let mut items = inv
            .item_slots()
            .iter()
            .map(|s| s.cloned())
            .collect::<Vec<_>>();
        let mut combined =
            pumpkin_inventory::OptionallyCombinedContainer::new(&mut inv, menu.as_deref_mut());
        let mut slots = combined.all_slots();
        for stack in slots[1..=side * side].iter().filter_map(|s| s.as_ref()) {
            if !insert(&mut items, stack.clone()) {
                return;
            }
        }
        let mut best: Option<(Vec<Option<ItemStack>>, Vec<Option<ItemStack>>)> = None;
        {
            let mut candidate = items.clone();
            let mut grid = vec![None; side * side];
            if recipe.arrange(&mut candidate, &mut grid, side, 1) {
                best = Some((candidate, grid));
            }
        }
        if all && best.is_some() {
            let (mut lo, mut hi) = (2u8, 64u8);
            while lo <= hi {
                let mid = lo + (hi - lo) / 2;
                let mut candidate = items.clone();
                let mut grid = vec![None; side * side];
                if recipe.arrange(&mut candidate, &mut grid, side, mid) {
                    best = Some((candidate, grid));
                    lo = mid + 1;
                } else {
                    hi = mid - 1;
                }
            }
        }
        let placed = if let Some((candidate, grid)) = best {
            for (slot, value) in slots[1..=side * side].iter_mut().zip(grid) {
                **slot = value;
            }
            let offset = if side == 2 { 9 } else { 10 };
            for (slot, value) in slots[offset..offset + 36].iter_mut().zip(candidate) {
                **slot = value;
            }
            true
        } else {
            false
        };
        drop(slots);
        if placed {
            combined.craft();
        }
        drop(inv);
        self.set_container_content(menu.as_deref_mut()).await;
        if !placed {
            self.client
                .enqueue_packet(&CGhost {
                    window: window.into(),
                    display: &recipe.wire,
                })
                .await;
        }
    }
}
pub(crate) struct CookingRecipe {
    pub counter_key: u16,
    pub output: Item,
    pub ticks: u16,
    pub experience: f64,
}

pub(crate) fn cooking_recipe(kind: &str, input: u16) -> Option<&'static CookingRecipe> {
    COOKING.get(kind)?.get(&input)
}

static COOKING: LazyLock<BTreeMap<&'static str, BTreeMap<u16, CookingRecipe>>> =
    LazyLock::new(|| {
        let mut result = BTreeMap::new();
        let data = &*DATA;
        for kind in ["smelting", "blasting", "smoking", "campfire_cooking"] {
            let name = format!("minecraft:{kind}");
            let mut recipes = BTreeMap::new();
            for recipe in data.iter().filter(|v| v["type"] == name) {
                let Some(output) = recipe["result"]["id"].as_str().and_then(item) else {
                    continue;
                };
                let mut ids = Vec::new();
                let value = &recipe["ingredient"];
                for key in value
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or(std::slice::from_ref(value))
                    .iter()
                    .filter_map(|v| v.as_str())
                {
                    if let Some(tag) = key.strip_prefix('#') {
                        ids.extend(
                            get_tag_values(RegistryKey::Item, tag)
                                .unwrap_or_default()
                                .iter()
                                .filter_map(|s| item(s).map(|i| i.id)),
                        );
                    } else if let Some(i) = item(key) {
                        ids.push(i.id);
                    }
                }
                // A tag or ingredient list represents a single recipe. Use its
                // lowest input ID as a stable key for the whole expansion.
                let Some(&counter_key) = ids.iter().min() else {
                    continue;
                };
                for id in ids {
                    recipes.entry(id).or_insert_with(|| CookingRecipe {
                        counter_key,
                        output: output.clone(),
                        ticks: recipe["cookingtime"]
                            .as_u64()
                            .unwrap_or(200)
                            .clamp(1, 32767) as u16,
                        experience: recipe["experience"].as_f64().unwrap_or_default(),
                    });
                }
            }
            result.insert(kind, recipes);
        }
        result
    });
