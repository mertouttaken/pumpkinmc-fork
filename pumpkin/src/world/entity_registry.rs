use crate::entity::{EntityBase, EntityId};
use std::{collections::HashMap, ops::Deref, sync::Arc};
use uuid::Uuid;

/// Both indexes live under the same world lock. Only expose shared map
/// access so replacement and removal cannot bypass the network ID index.
#[derive(Default)]
pub struct EntityRegistry {
    entries: HashMap<Uuid, Arc<dyn EntityBase>>,
    network_ids: HashMap<EntityId, Uuid>,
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

    pub fn insert(
        &mut self,
        key: Uuid,
        entity: Arc<dyn EntityBase>,
    ) -> Option<Arc<dyn EntityBase>> {
        let id = entity.get_entity().entity_id;
        let previous = self.entries.insert(key, entity);
        if let Some(old) = &previous {
            self.network_ids.remove(&old.get_entity().entity_id);
        }
        self.network_ids.insert(id, key);
        previous
    }

    pub fn remove(&mut self, key: &Uuid) -> Option<Arc<dyn EntityBase>> {
        let removed = self.entries.remove(key)?;
        self.network_ids.remove(&removed.get_entity().entity_id);
        Some(removed)
    }
}
