use crate::entity::{EntityBase, EntityId};
use pumpkin_data::entity::EntityType;
use std::{
    collections::{HashMap, HashSet},
    ops::Deref,
    sync::Arc,
};
use uuid::Uuid;

/// All secondary indexes live under the same world lock. Only expose shared map
/// access so replacement and removal cannot bypass any index.
#[derive(Default)]
pub struct EntityRegistry {
    entries: HashMap<Uuid, Arc<dyn EntityBase>>,
    network_ids: HashMap<EntityId, Uuid>,
    species: Vec<HashSet<Uuid>>,
    // The base item ID is immutable. Stack size and components are checked by absorb.
    drops: HashMap<u16, HashSet<Uuid>>,
}

impl Deref for EntityRegistry {
    type Target = HashMap<Uuid, Arc<dyn EntityBase>>;

    fn deref(&self) -> &Self::Target {
        &self.entries
    }
}

impl EntityRegistry {
    pub fn by_id(&self, id: EntityId) -> Option<&Arc<dyn EntityBase>> {
        self.entries.get(self.network_ids.get(&id)?)
    }

    #[inline]
    pub(crate) fn ids_of(&self, kind: EntityType) -> &HashSet<Uuid> {
        static EMPTY: std::sync::LazyLock<HashSet<Uuid>> = std::sync::LazyLock::new(HashSet::new);
        self.species
            .get(usize::from(kind.id))
            .unwrap_or_else(|| &EMPTY)
    }

    pub(crate) fn of_type(&self, kind: EntityType) -> impl Iterator<Item = &Arc<dyn EntityBase>> {
        self.ids_of(kind)
            .iter()
            .filter_map(|id| self.entries.get(id))
    }

    #[inline]
    pub fn items(&self) -> &HashSet<Uuid> {
        self.ids_of(EntityType::ITEM)
    }

    #[inline]
    pub fn exp_orbs(&self) -> &HashSet<Uuid> {
        self.ids_of(EntityType::EXPERIENCE_ORB)
    }

    #[inline]
    pub fn villagers(&self) -> &HashSet<Uuid> {
        self.ids_of(EntityType::VILLAGER)
    }

    #[inline]
    pub fn iron_golems(&self) -> &HashSet<Uuid> {
        self.ids_of(EntityType::IRON_GOLEM)
    }

    #[inline]
    pub fn hopper_minecarts(&self) -> &HashSet<Uuid> {
        self.ids_of(EntityType::HOPPER_MINECART)
    }

    #[inline]
    pub fn allays(&self) -> &HashSet<Uuid> {
        self.ids_of(EntityType::ALLAY)
    }

    pub fn dolphins(&self) -> &HashSet<Uuid> {
        self.ids_of(EntityType::DOLPHIN)
    }

    pub fn chest_carts(&self) -> &HashSet<Uuid> {
        self.ids_of(EntityType::CHEST_MINECART)
    }

    fn index_species(&mut self, key: Uuid, entity_type: EntityType) {
        let idx = usize::from(entity_type.id);
        if self.species.len() <= idx {
            self.species.resize_with(idx + 1, HashSet::new);
        }
        self.species[idx].insert(key);
    }

    pub(crate) fn drops_by_item(&self, id: u16) -> Option<&HashSet<Uuid>> {
        self.drops.get(&id)
    }

    fn unindex(&mut self, key: &Uuid, entity: &dyn EntityBase) {
        let entity_type = entity.get_entity().entity_type;
        self.network_ids.remove(&entity.get_entity().entity_id);
        if let Some(item) = entity.dropped_item() {
            let id = item.item_id();
            if let Some(bucket) = self.drops.get_mut(&id) {
                bucket.remove(key);
                if bucket.is_empty() {
                    self.drops.remove(&id);
                }
            }
        }
        self.species[usize::from(entity_type.id)].remove(key);
    }

    pub fn insert(
        &mut self,
        key: Uuid,
        entity: Arc<dyn EntityBase>,
    ) -> Option<Arc<dyn EntityBase>> {
        let ent = entity.get_entity();
        let id = ent.entity_id;
        let kind = ent.entity_type;
        let item_id = entity.dropped_item().map(|item| item.item_id());
        let previous = self.entries.insert(key, entity);
        if let Some(old) = &previous {
            self.unindex(&key, old.as_ref());
        }
        self.network_ids.insert(id, key);
        self.index_species(key, kind);
        if let Some(id) = item_id {
            self.drops.entry(id).or_default().insert(key);
        }
        previous
    }

    pub fn remove(&mut self, key: &Uuid) -> Option<Arc<dyn EntityBase>> {
        let removed = self.entries.remove(key)?;
        self.unindex(key, removed.as_ref());
        Some(removed)
    }
}
