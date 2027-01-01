//! Resolve saved structure work on the world tick, outside generation locks.
use super::World;
use crate::block::{interactive::Contents, spawner::MobSource};
use pumpkin_data::{block::Block, entity::EntityType, item::Item};
use pumpkin_util::{
    GameMode,
    math::{position::BlockPos, vector2::Vector2, vector3::Vector3},
};
use pumpkin_world::{chunk::StructureMarker, item::ItemStack};
use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
};

#[derive(Default)]
pub(super) struct Queue {
    pending: HashSet<Vector2<i32>>,
    order: VecDeque<(Vector2<i32>, u64)>,
    tick: u64,
}
fn loot(m: &StructureMarker) -> Vec<Option<ItemStack>> {
    let mut seed = m.seed as u32;
    let mut roll = |n: u32| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) % n
    };
    if matches!(
        m.kind.as_str(),
        "weaponsmith" | "toolsmith" | "armorer" | "library" | "temple" | "cartographer" | "village"
    ) {
        let mut slots = vec![None; 27];
        let start = roll(27) as usize;
        for i in 0..3 + roll(5) as usize {
            let (item, limit) = match (m.kind.as_str(), roll(100)) {
                ("weaponsmith" | "toolsmith", 0..=4) => (Item::DIAMOND, 3),
                ("weaponsmith", 5..=14) => (Item::IRON_SWORD, 1),
                ("toolsmith", 5..=14) => (Item::IRON_PICKAXE, 1),
                ("armorer", 0..=14) => (Item::IRON_HELMET, 1),
                ("weaponsmith" | "armorer" | "toolsmith", 15..=43) => (Item::IRON_INGOT, 5),
                ("weaponsmith" | "armorer" | "toolsmith", 44..=52) => (Item::GOLD_INGOT, 3),
                ("weaponsmith", 53..=64) => (Item::OBSIDIAN, 4),
                ("library", 0..=45) => (Item::BOOK, 4),
                ("cartographer", 0..=24) => (Item::MAP, 2),
                ("cartographer" | "library", 46..=75) => (Item::PAPER, 5),
                ("temple", 0..=40) => (Item::REDSTONE, 4),
                (_, 0..=16) => (Item::EMERALD, 2),
                (_, 17..=35) => (Item::POTATO, 5),
                (_, 36..=54) => (Item::WHEAT, 5),
                (_, 55..=75) => (Item::APPLE, 3),
                _ => (Item::BREAD, 4),
            };
            slots[(start + i * 7) % 27] = Some(ItemStack::new((1 + roll(limit)) as u8, item));
        }
        return slots;
    }
    let rare = match m.kind.as_str() {
        "village" => Item::EMERALD,
        "igloo" => Item::GOLDEN_APPLE,
        "swamp_hut" => Item::GLOWSTONE_DUST,
        "shipwreck" => Item::LAPIS_LAZULI,
        "mineshaft" => Item::POWERED_RAIL,
        "stronghold" => Item::ENDER_PEARL,
        "ancient_city" => Item::ECHO_SHARD,
        "monument" => Item::PRISMARINE_CRYSTALS,
        "trial" => Item::TRIAL_KEY,
        "outpost" => Item::CROSSBOW,
        "ruined_portal" => Item::OBSIDIAN,
        "pyramid" | "catacombs" => Item::GOLD_INGOT,
        _ => Item::REDSTONE,
    };
    let mut slots = vec![None; 27];
    let start = roll(27) as usize;
    slots[start] = Some(ItemStack::new(1, rare));
    for i in 1..=2 + roll(4) as usize {
        let item = match roll(6) {
            0 => Item::IRON_INGOT,
            1 => Item::ARROW,
            2 => Item::BREAD,
            3 => Item::COAL,
            4 => Item::STRING,
            _ => Item::GOLD_NUGGET,
        };
        slots[(start + 7 * i) % 27] = Some(ItemStack::new((1 + roll(5)) as u8, item));
    }
    if m.kind == "trial" {
        slots[(start + 1) % 27] = Some(ItemStack::new(1, Item::DIAMOND));
    }
    slots
}
impl World {
    pub(super) fn queue_structures(&self, p: Vector2<i32>) {
        self.enqueue(p, 0);
    }
    fn enqueue(&self, p: Vector2<i32>, delay: u64) {
        let mut q = self.structure_queue.lock().unwrap();
        if q.pending.insert(p) {
            let deadline = q.tick + delay;
            q.order.push_back((p, deadline));
        }
    }
    // Called while the inventory registry is exclusively locked. Opening a generated container
    // before its queued activation uses this same path.
    pub(crate) async fn take_structure_loot(&self, p: BlockPos) -> Vec<Option<ItemStack>> {
        let (key, local) = p.chunk_and_chunk_relative_position();
        let Some(chunk) = self.level.try_get_chunk(key).map(|v| v.value().clone()) else {
            return vec![];
        };
        let mut data = chunk.write().await;
        if !data
            .get_block(local.into())
            .and_then(pumpkin_world::block::registry::get_block_by_state_id)
            .is_some_and(|b| matches!(b.name, "barrel" | "chest"))
        {
            return vec![];
        }
        if let Some(i) = data
            .generation
            .markers
            .iter()
            .position(|m| m.x == p.0.x && m.y == p.0.y && m.z == p.0.z)
        {
            data.dirty = true;
            return loot(&data.generation.markers.swap_remove(i));
        }
        vec![]
    }
    pub(super) async fn tick_structures(self: &Arc<Self>) {
        let batch = {
            let mut q = self.structure_queue.lock().unwrap();
            q.tick += 1;
            let mut batch = Vec::new();
            for _ in 0..q.order.len().min(8) {
                let Some((p, deadline)) = q.order.pop_front() else {
                    break;
                };
                if q.tick < deadline {
                    q.order.push_back((p, deadline));
                    continue;
                }
                q.pending.remove(&p);
                batch.push(p);
            }
            batch
        };
        for key in batch {
            if !self.level.is_chunk_watched(&key) {
                continue;
            }
            let Some(chunk) = self.level.try_get_chunk(key).map(|c| c.value().clone()) else {
                continue;
            };
            let work = chunk.read().await.generation.markers.clone();
            for m in work {
                if m.x.div_euclid(16) != key.x
                    || m.z.div_euclid(16) != key.z
                    || !(-64..320).contains(&m.y)
                {
                    continue;
                }
                let p = BlockPos::new(m.x, m.y, m.z);
                let point =
                    Vector3::new(f64::from(m.x) + 0.5, f64::from(m.y), f64::from(m.z) + 0.5);
                let id = chunk
                    .read()
                    .await
                    .get_block(p.chunk_and_chunk_relative_position().1.into());
                let mut next = None;
                match m.kind.as_str() {
                    "trial" if id == Some(Block::TRIAL_SPAWNER.default_state_id) => {
                        next = self.trial(p, point, &m).await;
                    }
                    "spawner" if id == Some(Block::SPAWNER.default_state_id) => {
                        let kind = match m.seed.rem_euclid(3) {
                            0 => EntityType::ZOMBIE,
                            1 => EntityType::SKELETON,
                            _ => EntityType::SPIDER,
                        };
                        self.configure_spawner(p, kind).await;
                    }
                    "villager" | "pillager" | "witch" | "guardian" | "cat" | "iron_golem"
                    | "sheep" | "cow" => {
                        let kind = match m.kind.as_str() {
                            "villager" => EntityType::VILLAGER,
                            "cat" => EntityType::CAT,
                            "iron_golem" => EntityType::IRON_GOLEM,
                            "sheep" => EntityType::SHEEP,
                            "cow" => EntityType::COW,
                            "pillager" => EntityType::PILLAGER,
                            "guardian" => EntityType::GUARDIAN,
                            _ => EntityType::WITCH,
                        };
                        if !self
                            .spawn_checked_mob(kind, point, MobSource::Structure)
                            .await
                            && m.stage < 8
                        {
                            next = Some(m.stage + 1);
                        }
                    }
                    _ => {
                        // Existing worlds may still have pending barrel markers.
                        if let Some(b) =
                            id.and_then(pumpkin_world::block::registry::get_block_by_state_id)
                            && matches!(b.name, "barrel" | "chest")
                            && self.ensure_storage(p, &b).await.is_none()
                        {
                            next = Some(m.stage);
                        }
                    }
                }
                let mut data = chunk.write().await;
                if let Some(i) = data
                    .generation
                    .markers
                    .iter()
                    .position(|v| (v.x, v.y, v.z, v.stage) == (m.x, m.y, m.z, m.stage))
                {
                    if let Some(stage) = next {
                        data.generation.markers[i].stage = stage;
                        if stage != m.stage {
                            data.dirty = true;
                        }
                    } else {
                        data.generation.markers.swap_remove(i);
                        data.dirty = true;
                    }
                }
            }
            if !chunk.read().await.generation.markers.is_empty() {
                self.enqueue(key, 20);
            }
        }
    }
    async fn trial(
        self: &Arc<Self>,
        p: BlockPos,
        point: Vector3<f64>,
        m: &StructureMarker,
    ) -> Option<i32> {
        if !self.players.read().await.values().any(|player| {
            matches!(
                player.gamemode.load(),
                GameMode::Survival | GameMode::Adventure
            ) && player.position().squared_distance_to_vec(point) < 144.
        }) {
            return Some(m.stage);
        }
        if self.entities.read().await.values().any(|mob| {
            let e = mob.get_entity();
            matches!(
                e.entity_type.resource_name,
                "zombie" | "skeleton" | "spider"
            ) && e.pos.load().squared_distance_to_vec(point) < 576.
                && mob
                    .get_living_entity()
                    .is_some_and(|v| v.health.load() > 0.)
        }) {
            return Some(m.stage);
        }
        if m.stage >= 3 {
            let mut contents = Contents::default();
            contents.stage_slots(loot(m));
            return if self
                .place_with_contents(
                    &p,
                    Block::CHEST.default_state_id,
                    Block::TRIAL_SPAWNER.default_state_id,
                    contents,
                )
                .await
            {
                None
            } else {
                Some(m.stage)
            };
        }
        let kind = match m.stage {
            0 => EntityType::ZOMBIE,
            1 => EntityType::SPIDER,
            _ => EntityType::SKELETON,
        };
        let mut spawned = false;
        for dx in [-3., 3.] {
            spawned |= self
                .spawn_checked_mob(kind, point.add_raw(dx, 0., 2.), MobSource::Structure)
                .await;
        }
        Some(m.stage + i32::from(spawned))
    }
}
