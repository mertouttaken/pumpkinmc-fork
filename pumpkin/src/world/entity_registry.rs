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
    items: HashSet<Uuid>,
    exp_orbs: HashSet<Uuid>,
    villagers: HashSet<Uuid>,
    iron_golems: HashSet<Uuid>,
    hopper_minecarts: HashSet<Uuid>,
    allays: HashSet<Uuid>,
    dolphins: HashSet<Uuid>,
    chest_carts: HashSet<Uuid>,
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
    pub fn items(&self) -> &HashSet<Uuid> {
        &self.items
    }

    #[inline]
    pub fn exp_orbs(&self) -> &HashSet<Uuid> {
        &self.exp_orbs
    }

    #[inline]
    pub fn villagers(&self) -> &HashSet<Uuid> {
        &self.villagers
    }

    #[inline]
    pub fn iron_golems(&self) -> &HashSet<Uuid> {
        &self.iron_golems
    }

    #[inline]
    pub fn hopper_minecarts(&self) -> &HashSet<Uuid> {
        &self.hopper_minecarts
    }

    #[inline]
    pub fn allays(&self) -> &HashSet<Uuid> {
        &self.allays
    }

    pub fn dolphins(&self) -> &HashSet<Uuid> {
        &self.dolphins
    }

    pub fn chest_carts(&self) -> &HashSet<Uuid> {
        &self.chest_carts
    }

    fn index_species(&mut self, key: Uuid, entity_type: EntityType) {
        if entity_type == EntityType::ITEM {
            self.items.insert(key);
        } else if entity_type == EntityType::EXPERIENCE_ORB {
            self.exp_orbs.insert(key);
        } else if entity_type == EntityType::VILLAGER {
            self.villagers.insert(key);
        } else if entity_type == EntityType::IRON_GOLEM {
            self.iron_golems.insert(key);
        } else if entity_type == EntityType::HOPPER_MINECART {
            self.hopper_minecarts.insert(key);
        } else if entity_type == EntityType::ALLAY {
            self.allays.insert(key);
        } else if entity_type == EntityType::DOLPHIN {
            self.dolphins.insert(key);
        } else if entity_type == EntityType::CHEST_MINECART {
            self.chest_carts.insert(key);
        }
    }

    fn unindex_species(&mut self, key: &Uuid, entity_type: EntityType) {
        if entity_type == EntityType::ITEM {
            self.items.remove(key);
        } else if entity_type == EntityType::EXPERIENCE_ORB {
            self.exp_orbs.remove(key);
        } else if entity_type == EntityType::VILLAGER {
            self.villagers.remove(key);
        } else if entity_type == EntityType::IRON_GOLEM {
            self.iron_golems.remove(key);
        } else if entity_type == EntityType::HOPPER_MINECART {
            self.hopper_minecarts.remove(key);
        } else if entity_type == EntityType::ALLAY {
            self.allays.remove(key);
        } else if entity_type == EntityType::DOLPHIN {
            self.dolphins.remove(key);
        } else if entity_type == EntityType::CHEST_MINECART {
            self.chest_carts.remove(key);
        }
    }

    pub fn insert(
        &mut self,
        key: Uuid,
        entity: Arc<dyn EntityBase>,
    ) -> Option<Arc<dyn EntityBase>> {
        let ent = entity.get_entity();
        let id = ent.entity_id;
        let kind = ent.entity_type;
        let previous = self.entries.insert(key, entity);
        if let Some(old) = &previous {
            let old_ent = old.get_entity();
            self.network_ids.remove(&old_ent.entity_id);
            self.unindex_species(&key, old_ent.entity_type);
        }
        self.network_ids.insert(id, key);
        self.index_species(key, kind);
        previous
    }

    pub fn remove(&mut self, key: &Uuid) -> Option<Arc<dyn EntityBase>> {
        let removed = self.entries.remove(key)?;
        let ent = removed.get_entity();
        self.network_ids.remove(&ent.entity_id);
        self.unindex_species(key, ent.entity_type);
        Some(removed)
    }
}
