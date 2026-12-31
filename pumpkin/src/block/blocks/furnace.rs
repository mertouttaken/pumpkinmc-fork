use crate::{net::recipes::cooking_recipe, world::BlockFlags};
use pumpkin_data::tag::{RegistryKey, get_tag_values};
use pumpkin_inventory::{Container, FurnaceState};
use pumpkin_world::item::ItemStack;

use std::sync::Arc;

use crate::block::pumpkin_block::BlockMetadata;
use crate::entity::player::Player;
use crate::{block::registry::BlockActionResult, world::World};
use async_trait::async_trait;
use pumpkin_data::block::Block;
use pumpkin_data::item::Item;
use pumpkin_data::screen::WindowType;
use pumpkin_inventory::Furnace;
use pumpkin_util::math::position::BlockPos;

use crate::{block::pumpkin_block::PumpkinBlock, server::Server};

pub struct FurnaceBlock(pub &'static str);
impl BlockMetadata for FurnaceBlock {
    fn namespace(&self) -> &'static str {
        "minecraft"
    }
    fn id(&self) -> &'static str {
        self.0
    }
}

#[async_trait]
impl PumpkinBlock for FurnaceBlock {
    async fn normal_use(
        &self,
        block: &Block,
        player: &Player,
        _location: BlockPos,
        server: &Server,
        _world: &Arc<World>,
    ) {
        self.open_furnace_screen(block, player, _location, server)
            .await;
    }

    async fn use_with_item(
        &self,
        block: &Block,
        player: &Player,
        _location: BlockPos,
        _item: &Item,
        server: &Server,
        _world: &Arc<World>,
    ) -> BlockActionResult {
        self.open_furnace_screen(block, player, _location, server)
            .await;
        BlockActionResult::Consume
    }
}

impl FurnaceBlock {
    pub async fn open_furnace_screen(
        &self,
        block: &Block,
        player: &Player,
        location: BlockPos,
        server: &Server,
    ) {
        super::standard_open_container::<Furnace>(
            block,
            player,
            location,
            server,
            if self.0 == "smoker" {
                WindowType::Smoker
            } else if self.0 == "blast_furnace" {
                WindowType::BlastFurnace
            } else {
                WindowType::Furnace
            },
        )
        .await;
    }
}

pub(crate) fn recipe_kind(block: &str) -> Option<&'static str> {
    match block {
        "furnace" => Some("smelting"),
        "smoker" => Some("smoking"),
        "blast_furnace" => Some("blasting"),
        _ => None,
    }
}

static FUEL_TICKS_BY_ITEM: std::sync::LazyLock<Box<[u16]>> = std::sync::LazyLock::new(|| {
    let mut table = Vec::new();
    for item_id in 0..=u16::MAX {
        let Some(item) = Item::from_id(item_id) else {
            continue;
        };
        let idx = usize::from(item.id);
        if idx >= table.len() {
            table.resize(idx + 1, 0);
        }
        table[idx] = compute_fuel_ticks(item.registry_key);
    }
    table.into_boxed_slice()
});

#[inline]
pub(crate) fn fuel_ticks_by_id(item_id: u16) -> u16 {
    FUEL_TICKS_BY_ITEM
        .get(usize::from(item_id))
        .copied()
        .unwrap_or(0)
}

pub(crate) fn fuel_ticks(name: &str) -> u16 {
    Item::from_registry_key(name).map_or_else(
        || compute_fuel_ticks(name),
        |item| fuel_ticks_by_id(item.id),
    )
}

fn compute_fuel_ticks(name: &str) -> u16 {
    let tagged =
        |tag| get_tag_values(RegistryKey::Item, tag).is_some_and(|keys| keys.contains(&name));
    if tagged("minecraft:non_flammable_wood") {
        return 0;
    }
    match name {
        "lava_bucket" => 20000,
        "coal_block" => 16000,
        "blaze_rod" => 2400,
        "coal" | "charcoal" => 1600,
        "dried_kelp_block" => 4000,
        "bamboo" | "scaffolding" => 50,
        "stick" | "bowl" | "dead_bush" | "azalea" | "flowering_azalea" => 100,
        "wooden_sword" | "wooden_pickaxe" | "wooden_hoe" | "wooden_shovel" | "wooden_axe" => 200,
        "bow"
        | "crossbow"
        | "fishing_rod"
        | "ladder"
        | "chest"
        | "trapped_chest"
        | "barrel"
        | "crafting_table"
        | "bookshelf"
        | "chiseled_bookshelf"
        | "jukebox"
        | "note_block"
        | "cartography_table"
        | "smithing_table"
        | "fletching_table"
        | "loom"
        | "composter"
        | "lectern"
        | "daylight_detector"
        | "bamboo_mosaic"
        | "bamboo_mosaic_stairs"
        | "beehive"
        | "bee_nest"
        | "mangrove_roots" => 300,
        "bamboo_mosaic_slab" => 150,
        _ if tagged("minecraft:boats") => 1200,
        _ if tagged("minecraft:wooden_slabs") => 150,
        _ if tagged("minecraft:wooden_buttons")
            || tagged("minecraft:wool")
            || tagged("minecraft:saplings") =>
        {
            100
        }
        _ if tagged("minecraft:wool_carpets") => 67,
        _ if tagged("minecraft:wooden_doors") || tagged("minecraft:signs") => 200,
        _ if tagged("minecraft:hanging_signs") => 800,
        _ if [
            "minecraft:logs_that_burn",
            "minecraft:planks",
            "minecraft:wooden_stairs",
            "minecraft:wooden_fences",
            "minecraft:fence_gates",
            "minecraft:wooden_trapdoors",
            "minecraft:wooden_pressure_plates",
            "minecraft:banners",
        ]
        .into_iter()
        .any(tagged) =>
        {
            300
        }
        _ => 0,
    }
}

pub(crate) fn accepts_side(stack: &ItemStack, empty: bool) -> bool {
    fuel_ticks_by_id(stack.item.id) > 0 || (empty && stack.item.id == Item::BUCKET.id)
}

pub(crate) fn accepts_fuel(stack: &ItemStack) -> bool {
    fuel_ticks_by_id(stack.item.id) > 0
        || (stack.item.id == Item::BUCKET.id && stack.item_count == 1)
}

pub(crate) fn earned_xp(kind: &str, state: &FurnaceState) -> u32 {
    state.recipes.iter().fold(0u32, |xp, (&input, &count)| {
        let Some(recipe) = cooking_recipe(kind, input) else {
            return xp;
        };
        let value = recipe.experience * f64::from(count);
        xp.saturating_add(value.floor() as u32)
            .saturating_add(u32::from(rand::random::<f64>() < value.fract()))
    })
}

fn consume(slot: &mut Option<ItemStack>) {
    if let Some(stack) = slot {
        stack.item_count = stack.item_count.saturating_sub(1);
        if stack.item_count == 0 {
            *slot = None;
        }
    }
}

// All three slots and timers are protected by the same container lock.
fn advance(kind: &str, menu: &mut dyn Container, state: &mut FurnaceState) -> bool {
    let mut slots = menu.all_slots();
    let [input, fuel, output] = &mut *slots else {
        return false;
    };
    let mut changed = false;
    state.burn = state.burn.saturating_sub(1);
    let id = input.as_ref().map_or(0, |s| s.item.id);
    if state.input != id {
        state.progress = 0;
        state.input = id;
    }
    let Some(recipe) = cooking_recipe(kind, id) else {
        state.progress = 0;
        state.total = 0;
        return false;
    };
    let gameplay = &pumpkin_config::advanced_config().gameplay;
    let total_ticks =
        ((f64::from(recipe.ticks) / gameplay.furnace_cook_speed_multiplier).round() as u16).max(1);
    state.total = total_ticks;
    if output.as_ref().is_some_and(|s| {
        s.item.id != recipe.output.id
            || !s.patch.added.is_empty()
            || !s.patch.removed.is_empty()
            || s.item_count >= s.item.components.max_stack_size
    }) {
        state.progress = 0;
        return false;
    }
    if state.burn == 0
        && let Some(stack) = fuel.as_ref()
    {
        let name = stack.item.registry_key;
        let ticks = fuel_ticks_by_id(stack.item.id);
        if ticks > 0 {
            let base_ticks = if kind == "smelting" { ticks } else { ticks / 2 };
            state.duration = ((f64::from(base_ticks) * gameplay.furnace_fuel_duration_multiplier)
                .round() as u16)
                .max(1);
            state.burn = state.duration;
            consume(fuel);
            if name == "lava_bucket" && fuel.is_none() {
                **fuel = Some(ItemStack::new(1, Item::BUCKET));
            }
            changed = true;
        }
    }
    if state.burn == 0 {
        state.progress = state.progress.saturating_sub(2);
        return changed;
    }
    state.progress = state.progress.saturating_add(1);
    if state.progress < total_ticks {
        return changed;
    }
    if id == Item::WET_SPONGE.id
        && fuel
            .as_ref()
            .is_some_and(|s| s.item.id == Item::BUCKET.id && s.item_count == 1)
    {
        **fuel = Some(ItemStack::new(1, Item::WATER_BUCKET));
    }
    consume(input);
    if let Some(out) = output.as_mut() {
        out.item_count += 1
    } else {
        **output = Some(ItemStack::new(1, recipe.output.clone()))
    }
    state.progress = 0;
    if recipe.experience > 0. {
        let count = Arc::make_mut(&mut state.recipes)
            .entry(recipe.counter_key)
            .or_default();
        *count = count.saturating_add(1);
    }
    true
}

impl World {
    pub(crate) async fn tick_furnaces(self: &Arc<Self>) {
        let pending: Vec<_> = {
            let all = self.open_containers.read().await;
            if all.furnaces().is_empty() {
                return;
            }
            all.furnaces()
                .iter()
                .filter_map(|&id| {
                    let view = all.get(&id)?;
                    let kind = recipe_kind(view.get_block()?.name)?;
                    let pos = view.get_location()?;
                    let coord = pos.chunk_and_chunk_relative_position().0;
                    if !self.level.is_chunk_watched(&coord)
                        || self.level.try_get_chunk(coord).is_none()
                    {
                        return None;
                    }
                    let storage = view.contents();
                    // A viewer may be waiting for a plugin or a world operation.
                    // Do not stall the world tick while holding the registry guard.
                    let Ok(mut menu) = storage.try_lock() else {
                        return None;
                    };
                    let mut state = menu.furnace_state()?;
                    // Fast-path skip completely idle furnaces before advancing.
                    if state.burn == 0 && state.progress == 0 && state.total == 0 {
                        let slots = menu.all_slots_ref();
                        if slots[0].is_none() || slots[1].is_none() {
                            return None;
                        }
                    }
                    let previous = state.properties();
                    let old_input = state.input;
                    let changed = advance(kind, &mut **menu, &mut state);
                    let next = state.properties();
                    if changed || next != previous || state.input != old_input {
                        menu.set_furnace_state(state);
                    }
                    drop(menu);
                    let check_lit = previous[0] > 0 || next[0] > 0;
                    let viewers =
                        if (changed || previous != next) && view.get_number_of_players() > 0 {
                            view.all_player_ids()
                        } else {
                            Vec::new()
                        };
                    if !check_lit && !changed && viewers.is_empty() {
                        return None;
                    }
                    Some((id, pos, kind, storage, previous, next, changed, viewers))
                })
                .collect()
        };
        for (id, pos, kind, storage, previous, next, changed, viewers) in pending {
            if (previous[0] > 0 || next[0] > 0)
                && let Some(old_id) = crate::entity::ai::path::loaded_state(self, pos).await
                && let Some(block) = pumpkin_world::block::registry::get_block_by_state_id(old_id)
                && recipe_kind(block.name) == Some(kind)
            {
                let lit = if next[0] > 0 { "true" } else { "false" };
                let updated = crate::block::fixtures::state(&block, old_id, &[("lit", lit)]);
                if updated != old_id {
                    self.replace_block_state(&pos, old_id, updated, BlockFlags::NOTIFY_ALL)
                        .await;
                }
            }
            if changed {
                self.update_comparators(&pos).await;
            }
            for viewer in viewers {
                if let Some(player) = self.get_player_by_id(viewer).await
                    && player.open_container.load() == Some(id)
                {
                    if changed {
                        player
                            .set_container_content(Some(&mut *storage.lock().await))
                            .await;
                    }
                    for (key, value) in next.into_iter().enumerate() {
                        if previous[key] != value {
                            player.property(key as i16, value as i16).await;
                        }
                    }
                }
            }
        }
    }
}
