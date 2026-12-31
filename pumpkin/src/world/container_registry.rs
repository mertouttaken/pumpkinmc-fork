use pumpkin_inventory::OpenContainer;
use pumpkin_util::math::position::BlockPos;
use std::{
    collections::{HashMap, HashSet},
    ops::Deref,
};

/// Indexed container storage sharing the existing world/server `RwLock`.
/// All mutations go through these methods so position and active-block indexes
/// stay consistent with `entries`.
#[derive(Default)]
pub struct ContainerRegistry {
    entries: HashMap<u64, OpenContainer>,
    by_pos: HashMap<BlockPos, Vec<u64>>,
    hoppers: HashSet<u64>,
    furnaces: HashSet<u64>,
    brewing_stands: HashSet<u64>,
}

impl Deref for ContainerRegistry {
    type Target = HashMap<u64, OpenContainer>;

    fn deref(&self) -> &Self::Target {
        &self.entries
    }
}

impl ContainerRegistry {
    pub fn from_map(map: HashMap<u64, OpenContainer>) -> Self {
        let mut registry = Self {
            entries: HashMap::with_capacity(map.len()),
            by_pos: HashMap::with_capacity(map.len()),
            hoppers: HashSet::new(),
            furnaces: HashSet::new(),
            brewing_stands: HashSet::new(),
        };
        for (id, view) in map {
            registry.insert(id, view);
        }
        registry
    }

    fn index_pos(by_pos: &mut HashMap<BlockPos, Vec<u64>>, pos: BlockPos, id: u64) {
        let ids = by_pos.entry(pos).or_default();
        if !ids.contains(&id) {
            ids.push(id);
        }
    }

    fn unindex_pos(by_pos: &mut HashMap<BlockPos, Vec<u64>>, pos: BlockPos, id: u64) {
        if let Some(ids) = by_pos.get_mut(&pos) {
            ids.retain(|&existing| existing != id);
            if ids.is_empty() {
                by_pos.remove(&pos);
            }
        }
    }

    fn unindex_entry(&mut self, id: u64, view: &OpenContainer) {
        if let Some(pos) = view.get_location() {
            Self::unindex_pos(&mut self.by_pos, pos, id);
            if let Some(second) = view.second {
                Self::unindex_pos(&mut self.by_pos, second, id);
            }
        }
        self.hoppers.remove(&id);
        self.furnaces.remove(&id);
        self.brewing_stands.remove(&id);
    }

    pub fn insert(&mut self, id: u64, view: OpenContainer) -> Option<OpenContainer> {
        let previous = self.entries.insert(id, view);
        if let Some(old) = &previous {
            self.unindex_entry(id, old);
        }
        if let Some(current) = self.entries.get(&id) {
            let loc = current.get_location();
            let second = current.second;
            let block_name = current.get_block().map(|b| b.name);
            if let Some(pos) = loc {
                Self::index_pos(&mut self.by_pos, pos, id);
                if let Some(second) = second {
                    Self::index_pos(&mut self.by_pos, second, id);
                }
            }
            match block_name {
                Some("hopper") => {
                    self.hoppers.insert(id);
                }
                Some("furnace" | "smoker" | "blast_furnace") => {
                    self.furnaces.insert(id);
                }
                Some("brewing_stand") => {
                    self.brewing_stands.insert(id);
                }
                _ => {}
            }
        }
        previous
    }

    pub fn remove(&mut self, id: &u64) -> Option<OpenContainer> {
        let removed = self.entries.remove(id)?;
        self.unindex_entry(*id, &removed);
        Some(removed)
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&u64, &OpenContainer) -> bool) {
        let drop_ids: Vec<u64> = self
            .entries
            .iter()
            .filter_map(|(id, view)| (!keep(id, view)).then_some(*id))
            .collect();
        for id in drop_ids {
            self.remove(&id);
        }
    }

    /// Mutable access for viewer membership changes (`add_player` / `remove_player` / `close`).
    /// Use `relocate` to update a container's block position so `by_pos` stays in sync.
    pub fn get_mut(&mut self, id: &u64) -> Option<&mut OpenContainer> {
        self.entries.get_mut(id)
    }

    pub async fn relocate(
        &mut self,
        id: u64,
        location: Option<BlockPos>,
    ) -> Option<&mut OpenContainer> {
        let old_loc = self.entries.get(&id)?.get_location();
        let old_second = self.entries.get(&id)?.second;
        if let Some(pos) = old_loc {
            Self::unindex_pos(&mut self.by_pos, pos, id);
            if let Some(second) = old_second {
                Self::unindex_pos(&mut self.by_pos, second, id);
            }
        }
        let view = self.entries.get_mut(&id)?;
        view.set_location(location).await;
        let second = view.second;
        if let Some(pos) = location {
            Self::index_pos(&mut self.by_pos, pos, id);
            if let Some(second) = second {
                Self::index_pos(&mut self.by_pos, second, id);
            }
        }
        self.entries.get_mut(&id)
    }

    #[inline]
    pub fn ids_at(&self, pos: BlockPos) -> &[u64] {
        self.by_pos.get(&pos).map_or(&[], Vec::as_slice)
    }

    pub fn by_pos(&self, pos: BlockPos) -> Option<(u64, &OpenContainer)> {
        self.ids_at(pos)
            .iter()
            .find_map(|&id| self.entries.get(&id).map(|v| (id, v)))
    }

    pub fn by_pos_block(&self, pos: BlockPos, block_id: u16) -> Option<(u64, &OpenContainer)> {
        self.ids_at(pos).iter().find_map(|&id| {
            let v = self.entries.get(&id)?;
            (v.is_location(pos) && v.get_block().is_some_and(|b| b.id == block_id))
                .then_some((id, v))
        })
    }

    pub fn by_pos_named(&self, pos: BlockPos, name: &str) -> Option<(u64, &OpenContainer)> {
        self.ids_at(pos).iter().find_map(|&id| {
            let v = self.entries.get(&id)?;
            (v.is_location(pos) && v.get_block().is_some_and(|b| b.name == name)).then_some((id, v))
        })
    }

    pub fn by_pos_matching(
        &self,
        pos: BlockPos,
        mut predicate: impl FnMut(&OpenContainer) -> bool,
    ) -> Option<(u64, &OpenContainer)> {
        self.ids_at(pos).iter().find_map(|&id| {
            let v = self.entries.get(&id)?;
            (v.is_location(pos) && predicate(v)).then_some((id, v))
        })
    }

    #[inline]
    pub fn hoppers(&self) -> &HashSet<u64> {
        &self.hoppers
    }

    #[inline]
    pub fn furnaces(&self) -> &HashSet<u64> {
        &self.furnaces
    }

    #[inline]
    pub fn brewing_stands(&self) -> &HashSet<u64> {
        &self.brewing_stands
    }
}
