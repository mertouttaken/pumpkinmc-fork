use super::{
    drop_stack,
    fixtures::{contains_water, dir, prop, state},
};
use crate::{
    entity::player::Player,
    net::recipes::cooking_recipe,
    server::Server,
    world::{BlockFlags, World},
};
use pumpkin_data::{block::Block, entity::EntityType, item::Item, screen::WindowType};
use pumpkin_inventory::OpenContainer;
use pumpkin_util::{GameMode, math::position::BlockPos};
use pumpkin_world::{
    coordinates::ChunkRelativeBlockCoordinates,
    item::{ComponentPatch, ItemStack},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs, io,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering::Relaxed},
    },
};

#[derive(Clone, Serialize, Deserialize)]
struct Stack(String, u8, ComponentPatch);
impl Stack {
    fn full(s: &ItemStack) -> Self {
        Self(s.item.registry_key.into(), s.item_count, s.patch.clone())
    }
    fn single(s: &ItemStack) -> Self {
        Self(s.item.registry_key.into(), 1, s.patch.clone())
    }
    fn get(&self) -> Option<ItemStack> {
        Some(ItemStack {
            item: Item::from_registry_key(&self.0)?,
            item_count: self.1,
            patch: self.2.clone(),
        })
    }
}
#[derive(Clone, Serialize, Deserialize, Default)]
struct Occupant {
    #[serde(default)]
    data: Vec<u8>,
    #[serde(default)]
    elapsed: u32,
    uuid: String,
    health: f32,
    age: i32,
    remaining: u32,
    nectar: bool,
}
#[derive(Clone, Serialize, Deserialize, Default)]
pub(crate) struct Contents {
    items: Vec<(Stack, u16)>,
    // Published with the block. Whichever actor creates the inventory consumes it once.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    initial_slots: Vec<Option<Stack>>,
    page: u16,
    bees: Vec<Occupant>,
    #[serde(default)]
    copied: Vec<(i32, Vec<u8>)>,
    #[serde(default)]
    brush: Option<archaeology::Brush>,
    #[serde(default)]
    pulse: u8,
}
impl Contents {
    pub(crate) fn take_copied(&mut self) -> Vec<(i32, Vec<u8>)> {
        std::mem::take(&mut self.copied)
    }

    pub(crate) fn stage_slots(&mut self, items: Vec<Option<ItemStack>>) {
        self.initial_slots = items.iter().map(|s| s.as_ref().map(Stack::full)).collect();
    }

    fn campfire_nbt(&self) -> pumpkin_nbt::compound::NbtCompound {
        use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
        let mut tag = NbtCompound::new();
        tag.put_list(
            "Items",
            self.items
                .iter()
                .enumerate()
                .map(|(slot, (stack, _))| {
                    let mut item = NbtCompound::new();
                    item.put_byte("Slot", slot as i8);
                    item.put_string("id", format!("minecraft:{}", stack.0));
                    item.put_int("count", 1);
                    NbtTag::Compound(item)
                })
                .collect(),
        );
        tag
    }
    fn book(&self) -> Option<ItemStack> {
        self.items.first()?.0.get()
    }
    pub(crate) fn spill(
        self,
        w: &Arc<World>,
        pos: BlockPos,
    ) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async move {
            // Removal may win the race with inventory creation.
            for stack in self.initial_slots.into_iter().flatten() {
                if let Some(item) = stack.get() {
                    drop_stack(w, &pos, item).await;
                }
            }
            for (stack, _) in self.items {
                if let Some(s) = stack.get() {
                    drop_stack(w, &pos, s).await;
                }
            }
            if !self.bees.is_empty() {
                // A removed hive cannot retry. Prefer its vacated space, then a free neighbor.
                let mut exit = pos;
                for candidate in std::iter::once(pos).chain(
                    pumpkin_world::block::BlockDirection::all()
                        .map(|side| pos.offset(side.to_offset())),
                ) {
                    if clear_exit(w, candidate).await {
                        exit = candidate;
                        break;
                    }
                }
                for bee in self.bees {
                    release(w, exit, bee).await;
                }
            }
        })
    }
}
mod archaeology;
mod hive;
pub(crate) use hive::{bees_from_nbt, copy_components, copy_state, sherds};

pub(crate) fn import_interactive_entry(
    block_name: &str,
    tag: &pumpkin_nbt::compound::NbtCompound,
) -> Option<Contents> {
    match block_name {
        "suspicious_sand" | "suspicious_gravel" => {
            let brush = archaeology::from_nbt(tag)?;
            Some(Contents {
                brush: Some(brush),
                ..Contents::default()
            })
        }
        "beehive" | "bee_nest" => {
            let list = tag.get_list("bees")?;
            let bees = hive::occupants_from_nbt(list)?;
            if bees.is_empty() {
                return None;
            }
            Some(Contents {
                bees,
                ..Contents::default()
            })
        }
        "decorated_pot" => {
            let mut contents = Contents::default();
            if let Some(parts) = tag.get_list("sherds")
                && parts.len() <= 4
            {
                let mut out = Vec::new();
                let mut valid = true;
                out.push(parts.len() as u8);
                for part in parts {
                    let Some(name) = part.extract_string() else {
                        valid = false;
                        break;
                    };
                    let key = name.strip_prefix("minecraft:").unwrap_or(name);
                    let Some(item) = Item::from_registry_key(key) else {
                        valid = false;
                        break;
                    };
                    if item.registry_key != "brick"
                        && !item.registry_key.ends_with("_pottery_sherd")
                    {
                        valid = false;
                        break;
                    }
                    let mut n = usize::from(item.id);
                    while n >= 128 {
                        out.push((n as u8) | 128);
                        n >>= 7;
                    }
                    out.push(n as u8);
                }
                if valid {
                    contents.copied.push((61, out));
                }
            }
            if let Some(item_tag) = tag.get_compound("item")
                && let Some(stack) = crate::server::furnaces::import_stack(item_tag)
            {
                contents.items.push((
                    Stack(
                        stack.item.registry_key.into(),
                        stack.item_count,
                        stack.patch,
                    ),
                    0,
                ));
            }
            (contents.has_data() || !contents.items.is_empty()).then_some(contents)
        }
        _ => None,
    }
}

pub(crate) fn merge_imported_devices(
    root: &Path,
    imported: std::collections::BTreeMap<[i32; 3], (String, Contents)>,
) -> io::Result<usize> {
    if imported.is_empty() {
        return Ok(0);
    }
    let devices = Devices::load(root);
    if devices.failed {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Cannot merge interactive blocks into unreadable pumpkin-interactive-v1.json",
        ));
    }
    let mut added = 0;
    {
        let mut store = devices.entries.lock().unwrap();
        for ([x, y, z], entry) in imported {
            let pos = BlockPos::new(x, y, z);
            if !store.records.contains_key(&pos) {
                store.insert(pos, entry.0, entry.1);
                added += 1;
            }
        }
    }
    if added > 0 {
        devices.save(root)?;
    }
    Ok(added)
}
mod pending;
const FILE: &str = "pumpkin-interactive-v1.json";
type Records = HashMap<BlockPos, (String, Contents)>;

#[derive(Default)]
struct DeviceStore {
    records: Records,
    ticking: std::collections::HashSet<BlockPos>,
    hives: std::collections::HashSet<BlockPos>,
    by_chunk: HashMap<pumpkin_util::math::vector2::Vector2<i32>, Vec<BlockPos>>,
}

impl DeviceStore {
    fn is_ticking(name: &str, s: &Contents) -> bool {
        matches!(name, "conduit" | "bee_nest" | "beehive")
            || (name == "lectern" && s.pulse > 0)
            || (matches!(name, "campfire" | "soul_campfire") && !s.items.is_empty())
            || (matches!(name, "suspicious_sand" | "suspicious_gravel")
                && s.brush.as_ref().is_some_and(|b| b.progress > 0))
    }

    fn sync_flags(&mut self, pos: BlockPos) {
        if let Some((name, s)) = self.records.get(&pos) {
            if Self::is_ticking(name, s) {
                self.ticking.insert(pos);
            } else {
                self.ticking.remove(&pos);
            }
            if matches!(name.as_str(), "beehive" | "bee_nest") {
                self.hives.insert(pos);
            } else {
                self.hives.remove(&pos);
            }
        } else {
            self.ticking.remove(&pos);
            self.hives.remove(&pos);
        }
    }

    fn insert(
        &mut self,
        pos: BlockPos,
        name: String,
        contents: Contents,
    ) -> Option<(String, Contents)> {
        let prev = self.records.insert(pos, (name, contents));
        if prev.is_none() {
            let chunk = pos.chunk_and_chunk_relative_position().0;
            self.by_chunk.entry(chunk).or_default().push(pos);
        }
        self.sync_flags(pos);
        prev
    }

    fn remove(&mut self, pos: &BlockPos) -> Option<(String, Contents)> {
        let prev = self.records.remove(pos)?;
        self.ticking.remove(pos);
        self.hives.remove(pos);
        let chunk = pos.chunk_and_chunk_relative_position().0;
        if let Some(list) = self.by_chunk.get_mut(&chunk) {
            list.retain(|p| p != pos);
            if list.is_empty() {
                self.by_chunk.remove(&chunk);
            }
        }
        Some(prev)
    }
}

#[derive(Default)]
pub(crate) struct Devices {
    root: std::path::PathBuf,
    entries: Mutex<DeviceStore>,
    pub(crate) pending: pending::Pending,
    saving: Mutex<()>,
    lecterns: tokio::sync::Mutex<()>,
    transfer: tokio::sync::Mutex<()>,
    clock: AtomicU32,
    failed: bool,
}
impl Devices {
    pub(crate) fn load(path: &Path) -> Self {
        let mut devices = Self::load_entries(path);
        devices.root = path.to_owned();
        devices.pending = pending::Pending::load(path);
        devices
    }
    fn load_entries(path: &Path) -> Self {
        let bytes = match fs::read(path.join(FILE)) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Self::default(),
            Err(e) => {
                log::error!("Cannot read {FILE}: {e}");
                return Self {
                    failed: true,
                    ..Self::default()
                };
            }
        };
        match serde_json::from_slice::<Vec<(i64, (String, Contents))>>(&bytes) {
            Ok(records) => {
                let mut store = DeviceStore::default();
                for (packed, (name, contents)) in records {
                    store.insert(BlockPos::from_i64(packed), name, contents);
                }
                Self {
                    entries: Mutex::new(store),
                    ..Self::default()
                }
            }
            Err(e) => {
                log::error!("Cannot decode {FILE}: {e}");
                Self {
                    failed: true,
                    ..Self::default()
                }
            }
        }
    }
    pub(crate) fn save(&self, path: &Path) -> io::Result<()> {
        if self.failed {
            return Err(io::Error::other(
                "Refusing to overwrite unreadable interactive block data",
            ));
        }
        let _writer = self.saving.lock().unwrap();
        self.pending.save(path)?;
        let store = self.entries.lock().unwrap();
        let bytes = serde_json::to_vec(&store.records.iter().collect::<Vec<_>>())?;
        drop(store);
        pumpkin_world::data::write_bytes_atomic(&path.join(FILE), &bytes)
    }
    pub(crate) fn replace(
        &self,
        pos: BlockPos,
        old: &Block,
        new: &Block,
        placed: Option<Contents>,
    ) -> Option<Contents> {
        if old.id == new.id {
            return None;
        }
        let mut store = self.entries.lock().unwrap();
        let previous = store.remove(&pos);
        if let Some(contents) = placed {
            store.insert(pos, new.name.into(), contents);
        } else if matches!(new.name, "conduit" | "beehive" | "bee_nest") {
            store.insert(pos, new.name.into(), Contents::default());
        }
        previous.filter(|(k, _)| k == old.name).map(|(_, v)| v)
    }
    pub(crate) fn take_initial_slots(&self, pos: BlockPos, name: &str) -> Vec<Option<ItemStack>> {
        let mut store = self.entries.lock().unwrap();
        let Some((stored, contents)) = store.records.get_mut(&pos) else {
            return Vec::new();
        };
        if stored != name || contents.initial_slots.is_empty() {
            return Vec::new();
        }
        let slots = std::mem::take(&mut contents.initial_slots);
        let empty = !contents.has_data() && contents.items.is_empty();
        if empty {
            store.remove(&pos);
        } else {
            store.sync_flags(pos);
        }
        slots.into_iter().map(|s| s.and_then(|s| s.get())).collect()
    }
    pub(crate) fn checkpoint(&self) {
        if let Err(e) = self.save(&self.root) {
            log::error!("Cannot save {FILE}: {e}");
        }
    }
    pub(crate) fn snapshot_pick(
        &self,
        pos: BlockPos,
        block: &Block,
        state_id: u16,
        stack: &mut ItemStack,
    ) {
        let store = self.entries.lock().unwrap();
        if let Some((kind, contents)) = store.records.get(&pos)
            && kind == block.name
        {
            contents.snapshot_for_pick(block, state_id, &mut stack.patch.added);
            return;
        }
        drop(store);
        // Even a bee-free beehive with honey > 0 should preserve honey_level on Ctrl+Pick.
        if matches!(block.name, "beehive" | "bee_nest")
            && let Some(props) = block.properties(state_id)
        {
            let props = props.to_props();
            if props.iter().any(|(k, v)| k == "honey_level" && v != "0") {
                copy_state(&mut stack.patch.added, &props, &["honey_level"]);
            }
        }
    }
    pub(crate) fn chunk_entities(
        &self,
        chunk: pumpkin_util::math::vector2::Vector2<i32>,
    ) -> Vec<(BlockPos, String, pumpkin_nbt::compound::NbtCompound)> {
        let store = self.entries.lock().unwrap();
        let Some(positions) = store.by_chunk.get(&chunk) else {
            return Vec::new();
        };
        positions
            .iter()
            .filter_map(|p| {
                let (name, s) = store.records.get(p)?;
                let nbt = if name.ends_with("campfire") && !s.items.is_empty() {
                    Some(s.campfire_nbt())
                } else if name == "decorated_pot" {
                    s.pot_nbt()
                } else if matches!(name.as_str(), "suspicious_sand" | "suspicious_gravel") {
                    s.brush
                        .as_ref()
                        .filter(|b| b.progress > 0)
                        .and_then(archaeology::Brush::block_entity_nbt)
                } else {
                    None
                }?;
                Some((*p, name.clone(), nbt))
            })
            .collect()
    }
    pub(crate) fn signal(&self, pos: BlockPos) -> u8 {
        let store = self.entries.lock().unwrap();
        let Some((name, data)) = store.records.get(&pos) else {
            return 0;
        };
        let Some(stack) = data.book() else { return 0 };
        if name == "lectern" {
            let pages = pages(&stack);
            if pages <= 1 {
                15
            } else {
                (1 + 14 * data.page.min(pages - 1) / (pages - 1)) as u8
            }
        } else {
            (1 + 14 * u16::from(stack.item_count)
                / u16::from(stack.item.components.max_stack_size.max(1)))
            .min(15) as u8
        }
    }
}
fn pages(stack: &ItemStack) -> u16 {
    let Some((id, payload)) = stack
        .patch
        .added
        .iter()
        .find(|(id, _)| matches!(id, 43 | 44))
    else {
        return 1;
    };
    let mut input = payload.as_slice();
    use pumpkin_protocol::ser::NetworkReadExt;
    if *id == 44 {
        fn skip(bytes: &mut &[u8]) -> Option<()> {
            let len = usize::try_from(bytes.get_var_int().ok()?.0).ok()?;
            *bytes = bytes.get(len..)?;
            Some(())
        }
        if skip(&mut input).is_none() {
            return 1;
        }
        let Some((&filtered, tail)) = input.split_first() else {
            return 1;
        };
        input = tail;
        if filtered != 0 && skip(&mut input).is_none() {
            return 1;
        }
        if skip(&mut input).is_none() || input.get_var_int().is_err() {
            return 1;
        }
    }
    input.get_var_int().map_or(1, |v| v.0.clamp(1, 100) as u16)
}
async fn clear_exit(w: &World, pos: BlockPos) -> bool {
    let (key, relative) = pos.chunk_and_chunk_relative_position();
    let Some(chunk) = w
        .level
        .try_get_chunk(key)
        .map(|entry| entry.value().clone())
    else {
        return false;
    };
    let chunk = chunk.read().await;
    chunk
        .blocks
        .get_block(ChunkRelativeBlockCoordinates::from(relative))
        .and_then(|id| w.get_state_by_id(id).ok())
        .is_some_and(|s| s.collision_shapes.is_empty())
}

async fn hive_exit(w: &World, pos: BlockPos, b: &Block, id: u16) -> Option<BlockPos> {
    let front = pos.offset(dir(&prop(b, id, "facing")).to_offset());
    clear_exit(w, front).await.then_some(front)
}

async fn release(w: &Arc<World>, pos: BlockPos, stored: Occupant) {
    let _transfer = w.devices.transfer.lock().await;
    let Ok(uuid) = uuid::Uuid::parse_str(&stored.uuid) else {
        return;
    };
    if w.entities.read().await.contains_key(&uuid) {
        return;
    }
    let entity = crate::entity::Entity::new(
        uuid,
        w.clone(),
        pos.to_f64().add_raw(0., 0.2, 0.),
        EntityType::BEE,
        false,
    );
    let bee = crate::entity::mob::from_entity(entity).await;
    if let Some(m) = bee.mob() {
        m.living_entity.health.store(stored.health);
        let tag = stored.tag();
        let mut a = m.animal.lock().await;
        a.age = stored.age;
        a.love = tag.get_int("InLove").unwrap_or(0).max(0) as u32;
        a.bee_data = stored.data;
        a.hive_cooldown = 200;
        a.nectar = stored.nectar;
        if let Some([x, y, z]) = tag.get_int_array("FlowerPos") {
            a.flower = Some(BlockPos::new(*x, *y, *z));
        }
        if let Some([x, y, z]) = tag.get_int_array("HivePos") {
            a.hive = Some(BlockPos::new(*x, *y, *z));
        }
    }
    w.insert_entity(bee, true).await;
}
impl World {
    // Lock the loaded chunk before the entry map, matching the block removal path.
    async fn edit_device<T>(
        &self,
        pos: BlockPos,
        name: &str,
        edit: impl FnOnce(&mut Contents, u16) -> T,
    ) -> Option<T> {
        let (key, relative) = pos.chunk_and_chunk_relative_position();
        let chunk = self.level.try_get_chunk(key)?.value().clone();
        let chunk = chunk.read().await;
        let id = chunk
            .blocks
            .get_block(ChunkRelativeBlockCoordinates::from(relative))?;
        if Block::from_state_id(id)?.name != name || self.devices.failed {
            return None;
        }
        let mut store = self.devices.entries.lock().unwrap();
        let inserted = !store.records.contains_key(&pos);
        if inserted {
            store.insert(pos, name.to_owned(), Contents::default());
        }
        let result = {
            let Some((stored, contents)) = store.records.get_mut(&pos) else {
                return None;
            };
            if stored != name {
                return None;
            }
            edit(contents, id)
        };
        store.sync_flags(pos);
        Some(result)
    }
    async fn show_campfire(&self, pos: BlockPos) {
        self.invalidate_chunk_cache(pos.chunk_and_chunk_relative_position().0);
        let Ok((block, s)) = self.get_block_and_block_state(&pos).await else {
            return;
        };
        if !block.name.ends_with("campfire") {
            return;
        }
        let Some(kind) = s.block_entity_type else {
            return;
        };
        let Some(tag) = self
            .edit_device(pos, block.name, |s, _| s.campfire_nbt())
            .await
        else {
            return;
        };
        let raw = pumpkin_nbt::Nbt::new(String::new(), tag).write_unnamed();
        self.broadcast_packet_all(&pumpkin_protocol::client::play::CBlockEntityData::new(
            pos,
            (kind as i32).into(),
            raw.to_vec().into_boxed_slice(),
        ))
        .await;
    }
    pub(crate) async fn show_pot(&self, pos: BlockPos) {
        self.invalidate_chunk_cache(pos.chunk_and_chunk_relative_position().0);
        let Ok((block, s)) = self.get_block_and_block_state(&pos).await else {
            return;
        };
        if block.name != "decorated_pot" {
            return;
        }
        let Some(kind) = s.block_entity_type else {
            return;
        };
        let Some(tag) = self
            .edit_device(pos, block.name, |s, _| s.pot_nbt())
            .await
            .flatten()
        else {
            return;
        };
        let raw = pumpkin_nbt::Nbt::new(String::new(), tag).write_unnamed();
        self.broadcast_packet_all(&pumpkin_protocol::client::play::CBlockEntityData::new(
            pos,
            (kind as i32).into(),
            raw.to_vec().into_boxed_slice(),
        ))
        .await;
    }
    pub(crate) async fn discover_device(&self, pos: BlockPos, name: &str) {
        self.edit_device(pos, name, |_, _| ()).await;
    }
    pub(crate) async fn tick_devices(self: &Arc<Self>) {
        let tick = self.devices.clock.fetch_add(1, Relaxed);
        if tick % 20 == 0 {
            self.devices.pending.retry(self).await;
        }
        let entries: Vec<_> = {
            let store = self.devices.entries.lock().unwrap();
            if store.ticking.is_empty() {
                return;
            }
            store
                .ticking
                .iter()
                .filter_map(|p| {
                    let (name, s) = store.records.get(p)?;
                    let due = match name.as_str() {
                        "conduit" => tick % 40 == 0,
                        "bee_nest" | "beehive" => tick % 20 == 0,
                        "lectern" => s.pulse > 0,
                        "campfire" | "soul_campfire" => !s.items.is_empty(),
                        "suspicious_sand" | "suspicious_gravel" => {
                            s.brush.as_ref().is_some_and(|b| b.progress > 0)
                        }
                        _ => false,
                    };
                    due.then(|| (*p, name.clone()))
                })
                .collect()
        };
        for (pos, name) in entries {
            if self
                .level
                .try_get_chunk(pos.chunk_and_chunk_relative_position().0)
                .is_none()
            {
                continue;
            }
            let Ok((b, old)) = self.get_block_and_block_state(&pos).await else {
                continue;
            };
            if b.name != name {
                continue;
            }
            match b.name {
                "conduit" => self.conduit_tick(pos).await,
                "beehive" | "bee_nest" => self.hive_tick(pos, &b).await,
                "suspicious_sand" | "suspicious_gravel" => self.brush_tick(pos, &b).await,
                "lectern" => {
                    let _guard = self.devices.lecterns.lock().await;
                    if self
                        .edit_device(pos, b.name, |s, _| {
                            s.pulse = s.pulse.saturating_sub(1);
                            s.pulse == 0
                        })
                        .await
                        == Some(true)
                    {
                        self.replace_block_state(
                            &pos,
                            old.id,
                            state(&b, old.id, &[("powered", "false")]),
                            BlockFlags::NOTIFY_ALL,
                        )
                        .await;
                    }
                }
                _ => {
                    let done = self
                        .edit_device(pos, b.name, |s, id| {
                            let lit = prop(&b, id, "lit") == "true";
                            let mut results = vec![];
                            s.items.retain_mut(|(input, t)| {
                                let Some(stack) = input.get() else {
                                    return true;
                                };
                                let Some(recipe) =
                                    cooking_recipe("campfire_cooking", stack.item.id)
                                else {
                                    return true;
                                };
                                if lit {
                                    *t = t.saturating_add(1)
                                } else {
                                    *t = t.saturating_sub(2)
                                }
                                let cook_ticks = if recipe.ticks == 600 {
                                    pumpkin_config::advanced_config()
                                        .blocks
                                        .campfire_cook_time_ticks
                                } else {
                                    recipe.ticks
                                };
                                if *t >= cook_ticks {
                                    results.push(ItemStack::new(1, recipe.output.clone()));
                                    false
                                } else {
                                    true
                                }
                            });
                            results
                        })
                        .await
                        .unwrap_or_default();
                    if !done.is_empty() {
                        self.show_campfire(pos).await;
                    }
                    for result in done {
                        drop_stack(self, &pos.up(), result).await;
                    }
                }
            }
        }
    }
}
impl Player {
    pub(crate) async fn interactive_use(
        &self,
        server: &Server,
        w: &Arc<World>,
        b: &Block,
        pos: BlockPos,
        held: Option<&ItemStack>,
        slot: usize,
    ) -> bool {
        let can_edit = matches!(
            self.gamemode.load(),
            GameMode::Survival | GameMode::Creative
        );
        if !can_edit && !(b.name == "lectern" && self.gamemode.load() == GameMode::Adventure) {
            return false;
        }
        let name = held.map_or("", |s| s.item.registry_key);
        if let Some(stack) = held {
            if name == "painting" && b.name != "lectern" {
                return false;
            }
            if b.name == "lodestone" && name == "compass" {
                let mut compass = stack.clone();
                compass.item_count = 1;
                let mut bytes = vec![1];
                let dimension = w.dimension_type.name().to_string();
                crate::net::menus::string(&mut bytes, &dimension);
                let packed = ((i64::from(pos.0.x) & 0x3ffffff) << 38)
                    | ((i64::from(pos.0.z) & 0x3ffffff) << 12)
                    | (i64::from(pos.0.y) & 0xfff);
                bytes.extend(packed.to_be_bytes());
                bytes.push(1);
                compass.patch.added.retain(|x| x.0 != 54);
                compass.patch.removed.retain(|&k| k != 54);
                compass.patch.added.push((54, bytes));
                let mut inv = self.inventory.lock().await;
                if let Ok(Some(actual)) = inv.get_slot(slot).map(|s| s.as_ref())
                    && actual == stack
                    && actual.item_count == 1
                    && self.gamemode.load() != GameMode::Creative
                {
                    self.update_single_slot(&mut inv, slot, compass).await;
                    drop(inv);
                } else {
                    drop(inv);
                    if !self.consume_one(slot, stack, None).await {
                        return true;
                    }
                    self.return_stack(compass).await;
                }
                self.grant_action("minecraft:nether/use_lodestone").await;
                return true;
            }
            if super::structures::copper_use(self, w, b, pos, stack, slot).await {
                return true;
            }
        }
        let _guard = if b.name == "lectern" {
            Some(w.devices.lecterns.lock().await)
        } else {
            None
        };
        if b.name == "lectern" {
            if let Some((book, page)) = w
                .edit_device(pos, b.name, |s, _| Some((s.book()?, s.page)))
                .await
                .flatten()
            {
                let view = OpenContainer::new_empty_container::<pumpkin_inventory::Lectern>(
                    self.entity_id(),
                    Some(pos),
                    Some(b.clone()),
                );
                *view.contents().lock().await.all_slots()[0] = Some(book);
                let id = u64::from(server.new_container_id());
                self.world()
                    .await
                    .open_containers
                    .write()
                    .await
                    .insert(id, view);
                self.open_container.store(Some(id));
                self.open_container(server, WindowType::Lectern).await;
                self.property(0, page as i16).await;
                return true;
            }
            if !can_edit || !matches!(name, "writable_book" | "written_book") {
                return false;
            }
        } else if b.name == "decorated_pot" {
            if held.is_none() {
                if let Some(stack) = w
                    .edit_device(pos, b.name, |s, _| s.items.pop().and_then(|x| x.0.get()))
                    .await
                    .flatten()
                {
                    self.return_stack(stack).await;
                    w.update_comparators(&pos).await;
                }
                return true;
            }
        } else if matches!(b.name, "campfire" | "soul_campfire") {
            if !held.is_some_and(|s| cooking_recipe("campfire_cooking", s.item.id).is_some()) {
                return false;
            }
        } else if matches!(b.name, "beehive" | "bee_nest")
            && matches!(name, "shears" | "glass_bottle")
        {
            return self.harvest_honey(w, b, pos, slot, held.unwrap()).await;
        } else {
            return false;
        }
        let Some(stack) = held else { return false };
        if !self.consume_one(slot, stack, None).await {
            return true;
        }
        let inserted = w
            .edit_device(pos, b.name, |s, id| {
                if b.name == "decorated_pot" && !s.items.is_empty() {
                    let first = &mut s.items[0].0;
                    if first.get().as_ref() != Some(stack)
                        || first.1 >= stack.item.components.max_stack_size
                    {
                        return None;
                    }
                    first.1 += 1;
                } else {
                    if s.items.len() >= if b.name.ends_with("campfire") { 4 } else { 1 } {
                        return None;
                    }
                    s.items.push((Stack::single(stack), 0));
                    s.page = 0;
                }
                Some(id)
            })
            .await
            .flatten();
        if let Some(id) = inserted {
            if b.name.ends_with("campfire") {
                w.show_campfire(pos).await;
            }
            if b.name == "lectern" {
                w.replace_block_state(
                    &pos,
                    id,
                    state(b, id, &[("has_book", "true")]),
                    BlockFlags::NOTIFY_ALL,
                )
                .await;
            }
            w.update_comparators(&pos).await;
        } else if self.gamemode.load() != GameMode::Creative {
            let mut refund = stack.clone();
            refund.item_count = 1;
            self.return_stack(refund).await;
        }
        if b.name == "decorated_pot" {
            w.broadcast_packet_all(&pumpkin_protocol::client::play::CBlockAction::new(
                pos,
                1,
                u8::from(inserted.is_none()),
                i32::from(b.id).into(),
            ))
            .await;
        }

        true
    }
    pub(crate) async fn lectern_button(&self, server: &Server, button: i32, book: &ItemStack) {
        let Some(id) = self.open_container.load() else {
            return;
        };
        let Some(pos) = self
            .world()
            .await
            .open_containers
            .read()
            .await
            .get(&id)
            .and_then(|v| v.get_location())
        else {
            return;
        };
        let world = self.world().await;
        let _guard = world.devices.lecterns.lock().await;
        if self.open_container.load() != Some(id) {
            return;
        }
        let take = button == 3;
        if take
            && !matches!(
                self.gamemode.load(),
                GameMode::Survival | GameMode::Creative
            )
        {
            return;
        }
        let result = world
            .edit_device(pos, "lectern", |s, id| {
                if s.book().as_ref() != Some(book) {
                    return None;
                }
                let next = match button {
                    1 => s.page.saturating_sub(1),
                    2 => s.page + 1,
                    3 => 0,
                    100..=199 => (button - 100) as u16,
                    _ => return None,
                }
                .min(pages(book) - 1);
                if take {
                    s.items.clear();
                    s.pulse = 0;
                } else if next != s.page {
                    s.pulse = 2;
                } else {
                    return None;
                }
                s.page = next;
                Some((id, next))
            })
            .await
            .flatten();
        if let Some((old, page)) = result {
            let next = state(
                &Block::LECTERN,
                old,
                &[
                    ("has_book", if take { "false" } else { "true" }),
                    ("powered", if take { "false" } else { "true" }),
                ],
            );
            world
                .replace_block_state(&pos, old, next, BlockFlags::NOTIFY_ALL)
                .await;
            world.update_comparators(&pos).await;
            if take {
                super::blocks::close_workstations(&Block::LECTERN, self, pos, server).await;
                self.return_stack(book.clone()).await;
            } else {
                let ids = self
                    .world()
                    .await
                    .get_all_container_ids(pos, Block::LECTERN)
                    .await
                    .unwrap_or_default();
                let readers = world
                    .players
                    .read()
                    .await
                    .values()
                    .cloned()
                    .collect::<Vec<_>>();
                for viewer in readers {
                    if viewer
                        .open_container
                        .load()
                        .is_some_and(|id| ids.contains(&(id as u32)))
                    {
                        viewer.property(0, page as i16).await;
                    }
                }
            }
        }
    }
    async fn harvest_honey(
        &self,
        w: &Arc<World>,
        b: &Block,
        pos: BlockPos,
        slot: usize,
        stack: &ItemStack,
    ) -> bool {
        let Ok(id) = w.get_block_state_id(&pos).await else {
            return false;
        };
        if Block::from_state_id(id).is_none_or(|block| block.id != b.id)
            || prop(b, id, "honey_level") != "5"
        {
            return false;
        }
        let shears = stack.item.id == Item::SHEARS.id;
        if !shears && !self.consume_one(slot, stack, None).await {
            return true;
        }
        if !w
            .replace_block_state(
                &pos,
                id,
                state(b, id, &[("honey_level", "0")]),
                BlockFlags::NOTIFY_ALL,
            )
            .await
        {
            if !shears && self.gamemode.load() != GameMode::Creative {
                self.return_stack(ItemStack::new(1, Item::GLASS_BOTTLE))
                    .await;
            }
            return true;
        }
        if shears {
            self.wear(slot, stack).await;
            drop_stack(w, &pos, ItemStack::new(3, Item::HONEYCOMB)).await;
        } else {
            self.return_stack(ItemStack::new(1, Item::HONEY_BOTTLE))
                .await;
        }
        let mut below = pos;
        for _ in 0..5 {
            below = below.down();
            if let Ok((block, s)) = w.get_block_and_block_state(&below).await {
                if block.name.ends_with("campfire") && prop(&block, s.id, "lit") == "true" {
                    if !shears {
                        self.grant_action("minecraft:husbandry/safely_harvest_honey")
                            .await;
                    }
                    return true;
                }
                if s.is_solid {
                    break;
                }
            }
        }
        if let Some(exit) = hive_exit(w, pos, b, id).await {
            let occupants = w
                .edit_device(pos, b.name, |s, current| {
                    (prop(b, current, "facing") == prop(b, id, "facing"))
                        .then(|| std::mem::take(&mut s.bees))
                })
                .await
                .flatten()
                .unwrap_or_default();
            for bee in occupants {
                release(w, exit, bee).await;
            }
        }
        let bees: Vec<_> = w
            .entities
            .read()
            .await
            .values()
            .filter(|e| {
                e.get_entity().entity_type == EntityType::BEE
                    && e.get_entity()
                        .pos
                        .load()
                        .squared_distance_to_vec(pos.to_f64())
                        < 64.
            })
            .cloned()
            .collect();
        for bee in bees {
            if let Some(m) = bee.mob() {
                m.animal.lock().await.angry_at = Some((self.entity_id(), 400));
            }
        }
        true
    }
}
impl World {
    async fn hive_tick(self: &Arc<Self>, pos: BlockPos, b: &Block) {
        let Some(id) = self
            .edit_device(pos, b.name, |s, id| {
                for bee in &mut s.bees {
                    bee.elapsed = bee.elapsed.saturating_add(20).min(i32::MAX as u32);
                    bee.remaining = bee.remaining.saturating_sub(20);
                    bee.age -= bee.age.clamp(-20, 20);
                }
                s.bees.iter().any(|bee| bee.remaining == 0).then_some(id)
            })
            .await
            .flatten()
        else {
            return;
        };
        if shelter(self, pos).await {
            return;
        }
        let Some(exit) = hive_exit(self, pos, b, id).await else {
            return;
        };
        let Some(ready) = self
            .edit_device(pos, b.name, |s, current| {
                let mut ready = vec![];
                if current != id {
                    return ready;
                }
                for i in (0..s.bees.len()).rev() {
                    if s.bees[i].remaining == 0 {
                        ready.push(s.bees.remove(i));
                    }
                }
                ready
            })
            .await
        else {
            return;
        };
        for mut bee in ready {
            if bee.nectar
                && let Ok((current, old)) = self.get_block_and_block_state(&pos).await
                && current.id == b.id
            {
                let n = prop(b, old.id, "honey_level").parse::<u8>().unwrap_or(0);
                let next = state(b, old.id, &[("honey_level", &(n + 1).min(5).to_string())]);
                self.replace_block_state(&pos, old.id, next, BlockFlags::NOTIFY_ALL)
                    .await;
            }
            bee.nectar = false;
            release(self, exit, bee).await;
        }
    }
    async fn conduit_tick(self: &Arc<Self>, pos: BlockPos) {
        use pumpkin_data::entity::EffectType;
        let mut count = 0;
        for x in -2i32..=2 {
            for y in -2i32..=2 {
                for z in -2i32..=2 {
                    let p = BlockPos::new(pos.0.x + x, pos.0.y + y, pos.0.z + z);
                    if x.abs().max(y.abs()).max(z.abs()) < 2 {
                        let Some(id) = crate::entity::ai::path::loaded_state(self, p).await else {
                            return;
                        };
                        let Some(b) = Block::from_state_id(id) else {
                            return;
                        };
                        if !contains_water(&b, id) {
                            return;
                        }
                    } else if (x == 0 || y == 0 || z == 0)
                        && crate::entity::ai::path::loaded_state(self, p)
                            .await
                            .and_then(Block::from_state_id)
                            .is_some_and(|b| {
                                matches!(
                                    b.name,
                                    "prismarine"
                                        | "prismarine_bricks"
                                        | "dark_prismarine"
                                        | "sea_lantern"
                                )
                            })
                    {
                        count += 1;
                    }
                }
            }
        }
        if count < 16 {
            return;
        }
        let center = pos.to_f64();
        let rain = self.weather.lock().await.raining;
        for p in self
            .nearby_player_list(center, f64::from(count / 7 * 16))
            .await
            .into_iter()
        {
            let at = p.living_entity.entity.block_pos.load();
            if crate::entity::ai::path::loaded_state(self, at)
                .await
                .is_some_and(|id| Block::from_state_id(id).is_some_and(|b| contains_water(&b, id)))
                || (rain
                    && self
                        .loaded_top_block(pumpkin_util::math::vector2::Vector2::new(at.0.x, at.0.z))
                        .await
                        .is_some_and(|top| top <= at.0.y))
            {
                p.receive_effect(EffectType::ConduitPower, 260, 0, 1.).await;
            }
        }
        if count == 42 {
            let targets: Vec<_> = self
                .entities
                .read()
                .await
                .values()
                .filter(|e| {
                    if !e.get_living_entity().is_some_and(|l| l.health.load() > 0.) {
                        return false;
                    }
                    let e = e.get_entity();
                    e.pos.load().squared_distance_to_vec(center) <= 64.
                        && crate::entity::ai::goal::target_goal::TargetGoal::range_for(
                            e.entity_type.resource_name,
                        )
                        .is_some()
                })
                .cloned()
                .collect();
            for target in targets {
                if crate::entity::ai::path::loaded_state(self, target.get_entity().block_pos.load())
                    .await
                    .is_some_and(|id| {
                        Block::from_state_id(id).is_some_and(|b| contains_water(&b, id))
                    })
                {
                    target
                        .damage(4., pumpkin_data::damage::DamageType::MAGIC)
                        .await;
                    break;
                }
            }
        }
    }
}
async fn shelter(w: &World, pos: BlockPos) -> bool {
    let time = w.level_time.lock().await.query_daytime().rem_euclid(24000);
    (12542..23460).contains(&time) || (w.weather.lock().await.raining && w.rains_at(pos).await)
}

fn is_flower_block(block_id: u16) -> bool {
    static FLOWERS: std::sync::LazyLock<Box<[bool]>> = std::sync::LazyLock::new(|| {
        let mut table = Vec::new();
        if let Some(values) = pumpkin_data::tag::get_tag_values(
            pumpkin_data::tag::RegistryKey::Block,
            "minecraft:flowers",
        ) {
            for &name in values {
                if let Some(block) = Block::from_registry_key(name) {
                    let idx = usize::from(block.id);
                    if idx >= table.len() {
                        table.resize(idx + 1, false);
                    }
                    table[idx] = true;
                }
            }
        }
        table.into_boxed_slice()
    });
    FLOWERS.get(usize::from(block_id)).copied().unwrap_or(false)
}

impl crate::entity::mob::MobEntity {
    pub(crate) async fn bee_step(&self) -> bool {
        use crate::entity::ai::path::NavigatorGoal;
        use pumpkin_protocol::{
            client::play::{MetaDataType, Metadata},
            codec::var_int::VarInt,
        };
        let e = &self.living_entity.entity;
        let w = e.world.read().await.clone();
        let pos = e.pos.load();
        let (anger, nectar, stung, home, cooldown, flower, crops_grown, should_die, sync_meta) = {
            let mut a = self.animal.lock().await;
            let prev_flags =
                (if a.nectar { 8i8 } else { 0 }) | (if a.stung_ticks > 0 { 4 } else { 0 });
            let prev_anger = a.angry_at.map_or(0, |(_, t)| i32::from(t));
            let anger = a.angry_at;
            a.angry_at = anger.and_then(|(id, time)| (time > 1).then(|| (id, time - 1)));
            a.hive_cooldown = a.hive_cooldown.saturating_sub(1);
            let mut should_die = false;
            if a.stung_ticks > 0 {
                a.stung_ticks = a.stung_ticks.saturating_add(1);
                if a.stung_ticks >= 1100 {
                    should_die = true;
                }
            }
            let new_flags =
                (if a.nectar { 8i8 } else { 0 }) | (if a.stung_ticks > 0 { 4 } else { 0 });
            let new_anger = a.angry_at.map_or(0, |(_, t)| i32::from(t));
            let sync = prev_flags != new_flags || (prev_anger > 0) != (new_anger > 0);
            (
                anger,
                a.nectar,
                a.stung_ticks > 0,
                a.hive,
                a.hive_cooldown,
                a.flower,
                a.crops_grown,
                should_die,
                sync.then_some((new_flags, new_anger)),
            )
        };
        if let Some((flags, anger_time)) = sync_meta {
            e.send_meta_data(&[Metadata::new(17, MetaDataType::Byte, flags)])
                .await;
            e.send_meta_data(&[Metadata::new(18, MetaDataType::Integer, VarInt(anger_time))])
                .await;
        }
        if should_die {
            crate::entity::EntityBase::damage(
                self,
                100.0,
                pumpkin_data::damage::DamageType::GENERIC,
            )
            .await;
            return true;
        }
        let tick = w
            .devices
            .clock
            .load(Relaxed)
            .wrapping_add(e.entity_id as u32);
        // Pollenated bees fertilize growable crops directly below them (up to 10 per trip).
        if nectar && crops_grown < 10 && tick % 20 == 0 {
            let below = e.block_pos.load().down();
            if let Some(id) = crate::entity::ai::path::loaded_state(&w, below).await
                && let Some(block) = Block::from_state_id(id)
                && matches!(
                    block.name,
                    "wheat"
                        | "carrots"
                        | "potatoes"
                        | "beetroots"
                        | "melon_stem"
                        | "pumpkin_stem"
                        | "sweet_berry_bush"
                        | "torchflower_crop"
                )
            {
                let max_age = match block.name {
                    "beetroots" | "sweet_berry_bush" => 3u8,
                    "torchflower_crop" => 1u8,
                    _ => 7u8,
                };
                let age = prop(&block, id, "age").parse::<u8>().unwrap_or(max_age);
                if age < max_age {
                    let next = state(&block, id, &[("age", &(age + 1).to_string())]);
                    if w.replace_block_state(&below, id, next, BlockFlags::NOTIFY_ALL)
                        .await
                    {
                        self.animal.lock().await.crops_grown += 1;
                    }
                }
            }
        }
        let mut destination = None;
        if !stung && let Some((id, time)) = anger {
            if let Some(p) = w.get_player_by_id(id).await
                && p.gamemode.load() == GameMode::Survival
            {
                if time % 20 == 0 && p.position().squared_distance_to_vec(pos) < 3. {
                    if p.take_hit(
                        2.,
                        pumpkin_data::damage::DamageType::MOB_ATTACK,
                        false,
                        Some(pos),
                    )
                    .await
                    {
                        let poison_ticks = match w.current_difficulty() {
                            pumpkin_util::Difficulty::Normal => 200,
                            pumpkin_util::Difficulty::Hard => 360,
                            _ => 0,
                        };
                        if poison_ticks > 0 {
                            p.receive_effect(
                                pumpkin_data::entity::EffectType::Poison,
                                poison_ticks,
                                0,
                                1.0,
                            )
                            .await;
                        }
                        let flags = {
                            let mut a = self.animal.lock().await;
                            a.angry_at = None;
                            a.stung_ticks = 1;
                            (if a.nectar { 8i8 } else { 0 }) | 4
                        };
                        e.send_meta_data(&[Metadata::new(17, MetaDataType::Byte, flags)])
                            .await;
                        e.send_meta_data(&[Metadata::new(18, MetaDataType::Integer, VarInt(0))])
                            .await;
                    }
                }
                destination = Some(p.position().add_raw(0., 1., 0.));
            }
        } else if nectar || shelter(&w, e.block_pos.load()).await {
            let hive = {
                let store = w.devices.entries.lock().unwrap();
                let max_bees = pumpkin_config::advanced_config()
                    .blocks
                    .beehive_max_occupants;
                store
                    .hives
                    .iter()
                    .filter_map(|p| {
                        let (name, s) = store.records.get(p)?;
                        (s.bees.len() < max_bees)
                            .then(|| (*p, name.clone(), p.to_f64().squared_distance_to_vec(pos)))
                    })
                    .filter(|x| x.2 < 1024.)
                    .min_by(|a, b| {
                        (Some(a.0) != home)
                            .cmp(&(Some(b.0) != home))
                            .then(a.2.total_cmp(&b.2))
                    })
            };
            if let Some((p, name, d)) = hive {
                let Some(state_id) = crate::entity::ai::path::loaded_state(&w, p).await else {
                    return false;
                };
                let Some(b) = Block::from_state_id(state_id) else {
                    return false;
                };
                if b.name != name {
                    return false;
                }
                let entrance = p.offset(dir(&prop(&b, state_id, "facing")).to_offset());
                let approach = entrance.to_f64().add_raw(0., 0.4, 0.);
                if d <= 6.
                    && cooldown == 0
                    && pos.squared_distance_to_vec(approach) < 2.25
                    && crate::entity::ai::goal::target_goal::visible(
                        &w,
                        pos.add_raw(0., 0.25, 0.),
                        approach,
                    )
                    .await
                {
                    let _transfer = w.devices.transfer.lock().await;
                    let mut a = self.animal.lock().await;
                    a.hive = Some(p);
                    a.crops_grown = 0;
                    let age = a.age;
                    let mut tag = pumpkin_nbt::Nbt::read_unnamed(
                        &mut pumpkin_nbt::deserializer::NbtReadHelper::new(a.bee_data.as_slice()),
                    )
                    .map(|n| n.root_tag)
                    .unwrap_or_default();
                    tag.child_tags
                        .retain(|(k, _)| !matches!(k.as_str(), "InLove" | "HivePos" | "FlowerPos"));
                    tag.put_int("InLove", a.love as i32);
                    for (key, point) in [("HivePos", a.hive), ("FlowerPos", a.flower)] {
                        if let Some(pt) = point {
                            tag.put(
                                key,
                                pumpkin_nbt::tag::NbtTag::IntArray(
                                    vec![pt.0.x, pt.0.y, pt.0.z].into_boxed_slice(),
                                ),
                            );
                        }
                    }
                    drop(a);
                    let data = pumpkin_nbt::Nbt::new(String::new(), tag)
                        .write_unnamed()
                        .to_vec();
                    let health = self.living_entity.health.load();
                    if health > 0.
                        && w.edit_device(p, &name, |s, _| {
                            let max_bees = pumpkin_config::advanced_config()
                                .blocks
                                .beehive_max_occupants;
                            if s.bees.len() >= max_bees {
                                return false;
                            }
                            s.bees.push(Occupant {
                                uuid: e.entity_uuid.to_string(),
                                health,
                                age,
                                remaining: if nectar { 2400 } else { 600 },
                                nectar,
                                elapsed: 0,
                                data,
                            });
                            true
                        })
                        .await
                            == Some(true)
                    {
                        e.remove().await;
                        return true;
                    }
                }
                destination = Some(approach);
            }
        } else {
            let mut goal = flower;
            if let Some(p) = goal
                && (p.to_f64().squared_distance_to_vec(pos) > 1024.
                    || !crate::entity::ai::path::loaded_state(&w, p)
                        .await
                        .and_then(pumpkin_world::block::registry::get_block_id_by_state_id)
                        .is_some_and(is_flower_block))
            {
                goal = None;
            }
            if goal.is_none() && tick % 20 == 0 {
                let at = e.block_pos.load();
                let min_x = at.0.x - 6;
                let max_x = at.0.x + 6;
                let min_z = at.0.z - 6;
                let max_z = at.0.z + 6;
                let min_y = (at.0.y - 3).max(-64);
                let max_y = (at.0.y + 2).min(319);
                let mut best = f64::INFINITY;
                for cx in min_x.div_euclid(16)..=max_x.div_euclid(16) {
                    for cz in min_z.div_euclid(16)..=max_z.div_euclid(16) {
                        let key = pumpkin_util::math::vector2::Vector2::new(cx, cz);
                        let Some(chunk) = w.level.try_get_chunk(key).map(|c| c.value().clone())
                        else {
                            continue;
                        };
                        let guard = chunk.read().await;
                        let x0 = min_x.max(cx * 16);
                        let x1 = max_x.min(cx * 16 + 15);
                        let z0 = min_z.max(cz * 16);
                        let z1 = max_z.min(cz * 16 + 15);
                        for x in x0..=x1 {
                            let rx = x.rem_euclid(16);
                            for z in z0..=z1 {
                                let rz = z.rem_euclid(16);
                                for y in min_y..=max_y {
                                    let rel = ChunkRelativeBlockCoordinates::from(
                                        pumpkin_util::math::vector3::Vector3::new(rx, y, rz),
                                    );
                                    let Some(id) = guard.blocks.get_block(rel) else {
                                        continue;
                                    };
                                    if id == 0 {
                                        continue;
                                    }
                                    let Some(block_id) =
                                        pumpkin_world::block::registry::get_block_id_by_state_id(
                                            id,
                                        )
                                    else {
                                        continue;
                                    };
                                    if !is_flower_block(block_id) {
                                        continue;
                                    }
                                    let p = BlockPos::new(x, y, z);
                                    let d = p.to_f64().squared_distance_to_vec(pos);
                                    if d < best {
                                        goal = Some(p);
                                        best = d;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let mut gained_nectar = false;
            let mut a = self.animal.lock().await;
            a.flower = goal;
            if let Some(p) = goal {
                let hover = p
                    .to_f64()
                    .add_raw(0., 1.1 + 0.15 * (f64::from(tick) * 0.15).sin(), 0.);
                destination = Some(hover);
                if pos.squared_distance_to_vec(hover) < 2.25 {
                    a.pollen_ticks += 1;
                    if a.pollen_ticks >= 400 {
                        a.nectar = true;
                        a.pollen_ticks = 0;
                        a.crops_grown = 0;
                        gained_nectar = true;
                    }
                } else {
                    a.pollen_ticks = 0;
                }
            } else {
                a.pollen_ticks = 0;
            }
            let bee_flags =
                (if a.nectar { 8i8 } else { 0 }) | (if a.stung_ticks > 0 { 4 } else { 0 });
            drop(a);
            if gained_nectar {
                e.send_meta_data(&[Metadata::new(17, MetaDataType::Byte, bee_flags)])
                    .await;
            }
        }
        if let Some(destination) = destination {
            self.navigator.lock().await.set_progress(NavigatorGoal {
                current_progress: pos,
                destination,
                speed: 0.3,
            });
        }
        false
    }
}
