use pumpkin_data::{block::Block, item::Item};
use pumpkin_inventory::{BrewingStand, Chest, Dispenser, Furnace, OpenContainer};
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::item::ItemStack;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, io, path::Path};

// This version has one overworld and no block entity serializer. Keep the
// inventories alongside level.dat until chunks support native block entities.
#[derive(Serialize, Deserialize)]
struct SavedFurnace {
    pos: [i32; 3],
    #[serde(default)]
    second: Option<[i32; 3]>,
    block: String,
    #[serde(default)]
    disabled: u16,
    slots: Vec<Option<(String, u8)>>,
    #[serde(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    cooking: Option<(
        u16,
        u16,
        u16,
        u16,
        u16,
        std::collections::BTreeMap<u16, u32>,
    )>,
    #[serde(default)]
    brew: (i16, i16, u16),
    #[serde(default)]
    patches: Vec<pumpkin_world::item::ComponentPatch>,
}

#[path = "vanilla_import.rs"]
mod vanilla_import;

pub(crate) fn import_stack(
    tag: &pumpkin_nbt::compound::NbtCompound,
) -> Option<pumpkin_world::item::ItemStack> {
    vanilla_import::stack(tag, None)
}

pub(super) fn load(root: &Path) -> io::Result<HashMap<u64, OpenContainer>> {
    if std::env::var_os("PUMPKIN_IMPORT_VANILLA").is_some_and(|v| v == "1") {
        vanilla_import::run(root)?;
    }
    let bytes = match fs::read(root.join("pumpkin-furnaces-v1.json")) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(HashMap::new()),
        result => result?,
    };
    let records: Vec<SavedFurnace> = serde_json::from_slice(&bytes)?;
    restore_records(records)
}

fn restore_records(records: Vec<SavedFurnace>) -> io::Result<HashMap<u64, OpenContainer>> {
    let mut containers = HashMap::new();
    let mut seen = std::collections::HashSet::new();
    for record in records {
        let [x, y, z] = record.pos;
        if let Some(second) = record.second
            && (!matches!(record.block.as_str(), "chest" | "trapped_chest") || !seen.insert(second))
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if (!record.block.ends_with("shulker_box")
            && !matches!(
                record.block.as_str(),
                "furnace"
                    | "smoker"
                    | "blast_furnace"
                    | "barrel"
                    | "chest"
                    | "trapped_chest"
                    | "hopper"
                    | "brewing_stand"
                    | "dropper"
                    | "dispenser"
                    | "crafter"
            ))
            || !seen.insert(record.pos)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid furnace record",
            ));
        }
        let block = Block::from_registry_key(&record.block).ok_or(io::ErrorKind::InvalidData)?;
        fn restore<C: pumpkin_inventory::Container + Default + 'static>(
            record: SavedFurnace,
            pos: BlockPos,
            block: Block,
        ) -> io::Result<OpenContainer> {
            let mut storage = C::default();
            let slots = storage.all_slots();
            if slots.len() != record.slots.len() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            for (index, saved) in record.slots.into_iter().enumerate() {
                if let Some((key, count)) = saved {
                    let item = Item::from_registry_key(&key).ok_or(io::ErrorKind::InvalidData)?;
                    let mut stack = ItemStack::new(count, item);
                    stack.patch = record.patches.get(index).cloned().unwrap_or_default();
                    *slots[index] = Some(stack);
                }
            }
            drop(slots);
            if let Some((burn, duration, progress, total, input, recipes)) = record.cooking {
                storage.set_furnace_state(pumpkin_inventory::FurnaceState {
                    burn,
                    duration,
                    progress,
                    total,
                    input,
                    recipes: recipes.into(),
                });
            }
            if block.name == "crafter" {
                *storage.all_slots()[9] = None;
                storage.set_disabled_slots(record.disabled);
            }
            let mut view = OpenContainer::restored(storage, pos, block);
            let (fuel, ticks, ingredient) = record.brew;
            view.brew =
                std::sync::Arc::new(tokio::sync::Mutex::new(pumpkin_inventory::BrewState {
                    fuel,
                    ticks,
                    ingredient,
                }));
            Ok(view)
        }
        let pos = BlockPos::new(x, y, z);
        let second = record.second.map(|[x, y, z]| BlockPos::new(x, y, z));
        let mut view = match block.name {
            "chest" | "trapped_chest" if second.is_some() => {
                restore::<pumpkin_inventory::DoubleChest>(record, pos, block)?
            }
            "chest" | "trapped_chest" => restore::<Chest>(record, pos, block)?,
            "hopper" => restore::<pumpkin_inventory::Hopper>(record, pos, block)?,
            n if n.ends_with("shulker_box") => restore::<Chest>(record, pos, block)?,
            "barrel" => restore::<Chest>(record, pos, block)?,
            "brewing_stand" => restore::<BrewingStand>(record, pos, block)?,
            "dropper" | "dispenser" => restore::<Dispenser>(record, pos, block)?,
            "crafter" => restore::<pumpkin_inventory::Crafter>(record, pos, block)?,
            _ => restore::<Furnace>(record, pos, block)?,
        };
        view.second = second;
        containers.insert(containers.len() as u64, view);
    }
    Ok(containers)
}

pub(super) async fn save(root: &Path, containers: &HashMap<u64, OpenContainer>) -> io::Result<()> {
    let mut records = Vec::new();
    for container in containers.values() {
        let (Some(block), Some(pos)) = (container.get_block(), container.get_location()) else {
            continue;
        };
        if !block.name.ends_with("shulker_box")
            && !matches!(
                block.name,
                "furnace"
                    | "smoker"
                    | "blast_furnace"
                    | "barrel"
                    | "chest"
                    | "trapped_chest"
                    | "hopper"
                    | "brewing_stand"
                    | "dropper"
                    | "dispenser"
                    | "crafter"
            )
        {
            continue;
        }
        // Snapshot the stacks and their timers under a single lock.
        let (mut items, disabled, cooking) = {
            let contents = container.contents();
            let menu = contents.lock().await;
            (
                menu.all_slots_ref()
                    .iter()
                    .map(|slot| slot.cloned())
                    .collect::<Vec<_>>(),
                menu.disabled_slots(),
                menu.furnace_state().map(|s| {
                    (
                        s.burn,
                        s.duration,
                        s.progress,
                        s.total,
                        s.input,
                        (*s.recipes).clone(),
                    )
                }),
            )
        };
        if block.name == "crafter" {
            items.resize(9, None);
            items.push(None);
        }
        let state = *container.brew.lock().await;
        if disabled == 0
            && cooking
                .as_ref()
                .is_none_or(|(burn, _, progress, _, _, recipes)| {
                    *burn == 0 && *progress == 0 && recipes.is_empty()
                })
            && state.fuel == 0
            && items.iter().all(Option::is_none)
            && !block.name.ends_with("shulker_box")
            && !matches!(block.name, "chest" | "trapped_chest" | "hopper")
        {
            continue;
        }
        records.push(SavedFurnace {
            cooking,
            disabled,
            second: container.second.map(|p| [p.0.x, p.0.y, p.0.z]),
            brew: (state.fuel, state.ticks, state.ingredient),
            pos: [pos.0.x, pos.0.y, pos.0.z],
            block: block.name.to_owned(),
            patches: items
                .iter()
                .map(|i| i.as_ref().map(|s| s.patch.clone()).unwrap_or_default())
                .collect(),
            slots: items
                .into_iter()
                .map(|item| {
                    item.map(|stack| (stack.item.registry_key.to_owned(), stack.item_count))
                })
                .collect(),
        });
    }
    let dest = root.join("pumpkin-furnaces-v1.json");
    if records.is_empty() && !dest.exists() {
        return Ok(());
    }
    records.sort_by_key(|entry| entry.pos);
    pumpkin_world::data::write_atomic(&dest, |file| {
        serde_json::to_writer(file, &records)?;
        Ok(())
    })
}
