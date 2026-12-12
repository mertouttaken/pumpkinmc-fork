use pumpkin_data::{block::Block, item::Item};
use pumpkin_inventory::{Furnace, OpenContainer};
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::item::ItemStack;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, io, path::Path};

// This version has one overworld and no block entity serializer. Keep the
// inventories alongside level.dat until chunks support native block entities.
#[derive(Serialize, Deserialize)]
struct SavedFurnace {
    pos: [i32; 3],
    block: String,
    slots: [Option<(String, u8)>; 3],
}

pub(super) fn load(root: &Path) -> io::Result<HashMap<u64, OpenContainer>> {
    let mut containers = HashMap::new();
    let bytes = match fs::read(root.join("pumpkin-furnaces-v1.json")) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(containers),
        result => result?,
    };
    let records: Vec<SavedFurnace> = serde_json::from_slice(&bytes)?;
    let mut seen = std::collections::HashSet::new();
    for record in records {
        let [x, y, z] = record.pos;
        if !matches!(record.block.as_str(), "furnace" | "smoker") || !seen.insert(record.pos) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid furnace record",
            ));
        }
        let block = Block::from_registry_key(&record.block).ok_or(io::ErrorKind::InvalidData)?;
        let mut furnace = Furnace::default();
        for (slot, saved) in pumpkin_inventory::Container::all_slots(&mut furnace)
            .iter_mut()
            .zip(record.slots)
        {
            if let Some((key, count)) = saved {
                let item = Item::from_registry_key(&key).ok_or(io::ErrorKind::InvalidData)?;
                **slot = Some(ItemStack::new(count, item));
            }
        }
        containers.insert(
            containers.len() as u64,
            OpenContainer::restored(furnace, BlockPos::new(x, y, z), block),
        );
    }
    Ok(containers)
}

pub(super) async fn save(root: &Path, containers: &HashMap<u64, OpenContainer>) -> io::Result<()> {
    let mut records = Vec::new();
    for container in containers.values() {
        let (Some(block), Some(pos)) = (container.get_block(), container.get_location()) else {
            continue;
        };
        if !matches!(block.name, "furnace" | "smoker") {
            continue;
        }
        let items = container.snapshot_slots().await;
        if items.iter().all(Option::is_none) {
            continue;
        }
        let items: [Option<ItemStack>; 3] =
            items.try_into().map_err(|_| io::ErrorKind::InvalidData)?;
        records.push(SavedFurnace {
            pos: [pos.0.x, pos.0.y, pos.0.z],
            block: block.name.to_owned(),
            slots: items.map(|item| {
                item.map(|stack| (stack.item.registry_key.to_owned(), stack.item_count))
            }),
        });
    }
    let dest = root.join("pumpkin-furnaces-v1.json");
    if records.is_empty() && !dest.exists() {
        return Ok(());
    }
    records.sort_by_key(|entry| entry.pos);
    let temp = dest.with_extension("tmp");
    {
        let mut file = fs::File::create(&temp)?;
        serde_json::to_writer(&mut file, &records)?;
        file.sync_all()?;
    }
    fs::rename(temp, dest)
}
