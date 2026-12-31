use super::{MobEntity, World, from_type};
use pumpkin_data::{
    entity::EntityType,
    sound::Sound,
    tag::{RegistryKey, get_tag_values},
};
use pumpkin_util::math::position::BlockPos;
use std::sync::atomic::Ordering::Relaxed;

pub(crate) const TADPOLE_TICKS: i32 = 24_000;

async fn variant(world: &World, pos: BlockPos) -> i32 {
    let (chunk, _) = pos.chunk_and_chunk_relative_position();
    let section = (pos.0.y.div_euclid(16) + 4) as usize;
    let admin = world.admin.read().await;
    let Some(name) = admin
        .chunk_biomes
        .get(&chunk)
        .and_then(|v| v.get(section))
        .and_then(|id| pumpkin_registry::SYNCED_REGISTRIES.biome_name(*id))
    else {
        return 0;
    };
    let matches = |tag| {
        get_tag_values(RegistryKey::WorldgenBiome, tag)
            .is_some_and(|names| names.contains(&name.trim_start_matches("minecraft:")))
    };
    if matches("minecraft:spawns_warm_variant_frogs") {
        1
    } else if matches("minecraft:spawns_cold_variant_frogs") {
        2
    } else {
        0
    }
}

impl MobEntity {
    // Return true when the old entity must stop ticking. Never use the baby flag for Age.
    pub(super) async fn tadpole_tick(&self) -> bool {
        {
            let mut a = self.animal.lock().await;
            a.age = a.age.clamp(0, TADPOLE_TICKS - 1) + 1;
            if a.age < TADPOLE_TICKS {
                return false;
            }
        }
        let old = &self.living_entity;
        let e = &old.entity;
        let world = e.world.read().await.clone();
        let frog = from_type(EntityType::FROG, e.pos.load(), &world).await;
        let Some(m) = frog.mob() else {
            return false;
        };
        let next = &m.living_entity;
        let ne = &next.entity;
        let mut traits = e.item_traits.get().cloned().unwrap_or_default();
        traits.bucket = false;
        traits.persistent = true;
        if let Some(name) = e.custom_name_clone() {
            traits.name = Some(name.clone());
            ne.set_custom_name(name, true);
        } else {
            ne.persistent.store(true, Relaxed);
        }
        traits.variant = Some(variant(&world, ne.block_pos.load()).await);
        if ne.item_traits.set(traits).is_err() {
            return false;
        }
        m.from_spawner
            .store(self.from_spawner.load(Relaxed), Relaxed);
        ne.yaw.store(e.yaw.load());
        ne.head_yaw.store(e.head_yaw.load());
        ne.pitch.store(e.pitch.load());
        ne.velocity.store(e.velocity.load());
        ne.invulnerable.store(e.invulnerable.load(Relaxed), Relaxed);
        ne.on_fire.store(e.on_fire.load(Relaxed), Relaxed);
        next.burning.store(old.burning.load(Relaxed), Relaxed);
        next.last_player_hit.store(old.last_player_hit.load());
        next.player_hit_ticks
            .store(old.player_hit_ticks.load(Relaxed), Relaxed);
        next.looting.store(old.looting.load(Relaxed), Relaxed);
        let effects = old.active_effects.lock().await.clone();
        next.has_effects.store(!effects.is_empty(), Relaxed);
        *next.active_effects.lock().await = effects;
        {
            let mut entities = world.entities.write().await;
            if !entities
                .get(&e.entity_uuid)
                .is_some_and(|v| v.get_entity().entity_id == e.entity_id)
                || old.health.load() <= 0.
            {
                return true;
            }
            // A capture or feed may have won while the replacement was being prepared.
            let Ok(a) = self.animal.try_lock() else {
                return false;
            };
            if a.age < TADPOLE_TICKS
                || ne.chunk_pos.load() != e.chunk_pos.load()
                || entities.contains_key(&ne.entity_uuid)
                || !World::can_admit(&entities, frog.as_ref(), Some(e.entity_id))
            {
                return false;
            }
            entities.remove(&e.entity_uuid);
            entities.insert(ne.entity_uuid, frog.clone());
        }
        e.release_leash(None).await;
        e.forget_all().await;
        world.publish_spawn(frog.as_ref()).await;
        ne.play_sound(Sound::EntityTadpoleGrowUp).await;
        true
    }
}
