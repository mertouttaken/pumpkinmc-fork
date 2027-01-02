use crate::{
    entity::{
        EntityBase, ai::goal::target_goal::TargetGoal, animals::animal_kind, mob, player::Player,
    },
    world::World,
};
use pumpkin_data::entity::EntityType;
use pumpkin_protocol::{
    client::play::{CBlockEntityData, CWorldEvent},
    codec::var_int::VarInt,
};
use pumpkin_util::{
    Difficulty, GameMode,
    math::{
        boundingbox::{BoundingBox, EntityDimensions},
        position::BlockPos,
        vector3::Vector3,
    },
};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, io, sync::Arc};

#[derive(Serialize, Deserialize, Clone)]
pub struct Spawner {
    pos: [i32; 3],
    pub(crate) kind: String,
    delay: i16,
}
pub type Spawners = HashMap<BlockPos, Spawner>;
const FILE: &str = "pumpkin-spawners-v1.json";
pub fn load(root: &std::path::Path) -> io::Result<Spawners> {
    let path = root.join(FILE);
    let data = match fs::read(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Spawners::new()),
        v => v?,
    };
    let entries: Vec<Spawner> = serde_json::from_slice(&data)?;
    let mut all = Spawners::new();
    for s in entries {
        let [x, y, z] = s.pos;
        all.insert(BlockPos::new(x, y, z), s);
    }
    Ok(all)
}
impl Spawner {
    fn packet(&self, pos: BlockPos) -> CBlockEntityData {
        #[derive(Serialize)]
        struct Mob {
            id: String,
        }
        #[derive(Serialize)]
        struct Data {
            entity: Mob,
        }
        #[allow(non_snake_case)]
        #[derive(Serialize)]
        struct Tag {
            Delay: i16,
            SpawnData: Data,
            MinSpawnDelay: i16,
            MaxSpawnDelay: i16,
            SpawnCount: i16,
            MaxNearbyEntities: i16,
            RequiredPlayerRange: i16,
            SpawnRange: i16,
        }
        let cfg = &pumpkin_config::advanced_config().spawner;
        let mut bytes = vec![];
        pumpkin_nbt::serializer::to_bytes_unnamed(
            &Tag {
                Delay: self.delay,
                SpawnData: Data {
                    entity: Mob {
                        id: format!("minecraft:{}", self.kind),
                    },
                },
                MinSpawnDelay: cfg.min_spawn_delay,
                MaxSpawnDelay: cfg.max_spawn_delay,
                SpawnCount: cfg.spawn_count,
                MaxNearbyEntities: cfg.max_nearby_entities,
                RequiredPlayerRange: cfg.required_player_range,
                SpawnRange: cfg.spawn_range,
            },
            &mut bytes,
        )
        .expect("spawner tag");
        CBlockEntityData::new(
            pos,
            VarInt(pumpkin_macros::block_entity!("mob_spawner") as i32),
            bytes.into_boxed_slice(),
        )
    }
}
fn active_player(p: &Player) -> bool {
    p.has_client_loaded()
        && p.gamemode.load() != GameMode::Spectator
        && p.living_entity.health.load() > 0.
}

pub(crate) fn hostile(name: &str) -> bool {
    TargetGoal::range_for(name).is_some()
        || matches!(
            name,
            "phantom" | "shulker" | "piglin" | "zombified_piglin" | "breeze" | "illusioner"
        )
}

fn live_mob(m: &dyn EntityBase) -> bool {
    m.mob().is_some() && m.get_living_entity().is_some_and(|l| l.health.load() > 0.)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SpawnCategory {
    Animals,
    Monsters,
    WaterCreatures,
    WaterAmbient,
    Ambient,
}

fn in_category(name: &str, category: SpawnCategory) -> bool {
    match category {
        SpawnCategory::Animals => animal_kind(name),
        SpawnCategory::Monsters => hostile(name),
        SpawnCategory::WaterCreatures => matches!(name, "squid" | "dolphin"),
        SpawnCategory::WaterAmbient => {
            matches!(
                name,
                "cod" | "salmon" | "tropical_fish" | "pufferfish" | "glow_squid"
            )
        }
        SpawnCategory::Ambient => name == "bat",
    }
}

pub(crate) fn is_spawnable_surface(state_id: u16) -> bool {
    static SPAWNABLE: std::sync::LazyLock<Box<[bool]>> = std::sync::LazyLock::new(|| {
        let mut table = Vec::new();
        for block_id in 0..=u16::MAX {
            let Some(block) = pumpkin_data::block::Block::from_id(block_id) else {
                continue;
            };
            let forbidden = matches!(
                block.name,
                "bedrock"
                    | "barrier"
                    | "ice"
                    | "frosted_ice"
                    | "tinted_glass"
                    | "scaffolding"
                    | "redstone_block"
                    | "magma_block"
            ) || block.name.ends_with("_leaves")
                || block.name.ends_with("glass")
                || block.name.ends_with("glass_pane");
            for state in block.states {
                let idx = usize::from(state.id);
                if idx >= table.len() {
                    table.resize(idx + 1, false);
                }
                if forbidden {
                    continue;
                }
                let st = state.get_state();
                if !st.is_solid || st.is_liquid {
                    continue;
                }
                let full_top = pumpkin_world::block::registry::get_opacity_by_state_id(state.id)
                    == 15
                    || (pumpkin_world::block::registry::get_face_occlusion_by_state_id(state.id)
                        & pumpkin_world::block::registry::LIGHT_FACE_POS_Y)
                        != 0;
                table[idx] = full_top;
            }
        }
        table.into_boxed_slice()
    });
    SPAWNABLE
        .get(usize::from(state_id))
        .copied()
        .unwrap_or(false)
}

fn is_snowy_biome(biome: &str) -> bool {
    matches!(
        biome,
        "snowy_plains"
            | "snowy_taiga"
            | "snowy_beach"
            | "snowy_slopes"
            | "ice_spikes"
            | "frozen_peaks"
            | "jagged_peaks"
            | "grove"
            | "frozen_river"
            | "frozen_ocean"
            | "deep_frozen_ocean"
    )
}

fn pick_weighted<'a>(pool: &[(&'a str, u16)]) -> Option<&'a str> {
    let total: u32 = pool.iter().map(|(_, w)| u32::from(*w)).sum();
    if total == 0 {
        return None;
    }
    let mut roll = rand::random::<u32>() % total;
    for &(name, weight) in pool {
        let w = u32::from(weight);
        if roll < w {
            return Some(name);
        }
        roll -= w;
    }
    pool.last().map(|(name, _)| *name)
}

fn pick_passive_species(biome: &str, floor_name: &str) -> Option<&'static str> {
    match biome {
        "mushroom_fields" => (floor_name == "mycelium").then_some("mooshroom"),
        "desert" => matches!(floor_name, "sand" | "red_sand" | "grass_block").then_some("rabbit"),
        b if is_snowy_biome(b) => {
            if !matches!(floor_name, "snow_block" | "grass_block") {
                return None;
            }
            if matches!(b, "grove" | "snowy_taiga") {
                pick_weighted(&[("rabbit", 4), ("wolf", 4), ("fox", 4), ("polar_bear", 1)])
            } else {
                pick_weighted(&[("rabbit", 10), ("polar_bear", 1)])
            }
        }
        "swamp" | "mangrove_swamp" => {
            if floor_name == "mud" {
                Some("frog")
            } else if floor_name == "grass_block" {
                pick_weighted(&[
                    ("frog", 10),
                    ("sheep", 10),
                    ("pig", 10),
                    ("chicken", 10),
                    ("cow", 8),
                ])
            } else {
                None
            }
        }
        "jungle" | "bamboo_jungle" | "sparse_jungle" => {
            if floor_name != "grass_block" {
                return None;
            }
            if biome == "bamboo_jungle" {
                pick_weighted(&[
                    ("panda", 20),
                    ("parrot", 20),
                    ("chicken", 10),
                    ("pig", 10),
                    ("sheep", 8),
                    ("cow", 6),
                ])
            } else {
                pick_weighted(&[
                    ("parrot", 20),
                    ("chicken", 10),
                    ("pig", 10),
                    ("sheep", 10),
                    ("cow", 8),
                ])
            }
        }
        "savanna" | "savanna_plateau" | "windswept_savanna" => {
            if floor_name != "grass_block" {
                return None;
            }
            if biome == "windswept_savanna" {
                pick_weighted(&[
                    ("llama", 8),
                    ("horse", 6),
                    ("sheep", 12),
                    ("pig", 10),
                    ("chicken", 10),
                    ("cow", 8),
                ])
            } else {
                pick_weighted(&[
                    ("horse", 8),
                    ("sheep", 12),
                    ("pig", 10),
                    ("chicken", 10),
                    ("cow", 8),
                ])
            }
        }
        "taiga" | "old_growth_pine_taiga" | "old_growth_spruce_taiga" => {
            if !matches!(floor_name, "grass_block" | "podzol") {
                return None;
            }
            pick_weighted(&[
                ("wolf", 8),
                ("fox", 8),
                ("rabbit", 4),
                ("sheep", 12),
                ("pig", 10),
                ("chicken", 10),
                ("cow", 8),
            ])
        }
        _ => {
            if floor_name != "grass_block" {
                return None;
            }
            pick_weighted(&[("sheep", 12), ("pig", 10), ("chicken", 10), ("cow", 8)])
        }
    }
}

fn pick_hostile_species(
    biome: &str,
    spawn_y: i32,
    open_sky: bool,
    moon_brightness: f32,
) -> Option<&'static str> {
    if biome == "mushroom_fields" {
        return None;
    }
    if matches!(biome, "swamp" | "mangrove_swamp") {
        let slime_weight = if (51..=69).contains(&spawn_y)
            && moon_brightness > 0.0
            && rand::random::<f32>() < moon_brightness
        {
            25
        } else {
            0
        };
        return pick_weighted(&[
            ("spider", 100),
            ("zombie", 95),
            ("zombie_villager", 5),
            ("skeleton", 50),
            ("bogged", 50),
            ("creeper", 100),
            ("slime", slime_weight),
            ("enderman", 10),
            ("witch", 5),
        ]);
    }
    let chosen = pick_weighted(&[
        ("spider", 100),
        ("zombie", 95),
        ("zombie_villager", 5),
        ("skeleton", 100),
        ("creeper", 100),
        ("enderman", 10),
        ("witch", 5),
    ])?;
    if biome == "desert" && chosen == "zombie" && open_sky && rand::random::<u8>() % 5 != 0 {
        return Some("husk");
    }
    if is_snowy_biome(biome) && chosen == "skeleton" && open_sky && rand::random::<u8>() % 5 != 0 {
        return Some("stray");
    }
    Some(chosen)
}

fn pick_water_species(biome: &str, y: i32, ambient: bool) -> Option<&'static str> {
    if ambient {
        if y <= 30 {
            return Some("glow_squid");
        }
        if !(45..=63).contains(&y) {
            return None;
        }
        return match biome {
            "warm_ocean" => pick_weighted(&[("tropical_fish", 25), ("pufferfish", 15)]),
            "lukewarm_ocean" | "deep_lukewarm_ocean" => {
                pick_weighted(&[("tropical_fish", 25), ("pufferfish", 5), ("cod", 15)])
            }
            "river" | "frozen_river" => Some("salmon"),
            "cold_ocean" | "deep_cold_ocean" | "frozen_ocean" | "deep_frozen_ocean" => {
                pick_weighted(&[("cod", 15), ("salmon", 15)])
            }
            _ => pick_weighted(&[("cod", 10), ("salmon", 5)]),
        };
    }
    if !(45..=63).contains(&y) {
        return None;
    }
    match biome {
        "warm_ocean" | "lukewarm_ocean" | "deep_lukewarm_ocean" | "ocean" | "deep_ocean" => {
            pick_weighted(&[("squid", 3), ("dolphin", 1)])
        }
        _ => Some("squid"),
    }
}

pub(crate) enum MobSource {
    Structure,
    Natural {
        category: SpawnCategory,
        limit: usize,
    },
    Spawner(BlockPos),
    Village(Vector3<f64>),
}

impl World {
    // Check the entire spawn box, including overhanging geometry in the block below.
    // Do not force-load a neighbor to spawn a wide mob near a chunk boundary.
    async fn spawn_space(
        &self,
        kind: EntityType,
        point: Vector3<f64>,
        allow_water: bool,
    ) -> Option<BoundingBox> {
        let bounds = BoundingBox::new_from_pos(
            point.x,
            point.y,
            point.z,
            &EntityDimensions {
                width: kind.dimension[0],
                height: kind.dimension[1],
            },
        );
        if !self.valid_height(bounds.min.y.floor() as i32)
            || !self.valid_height(bounds.max.y.ceil() as i32 - 1)
        {
            return None;
        }
        let min_x = bounds.min.x.floor() as i32;
        let max_x = bounds.max.x.ceil() as i32;
        let min_z = bounds.min.z.floor() as i32;
        let max_z = bounds.max.z.ceil() as i32;
        let min_y = (bounds.min.y.floor() as i32 - 1).max(-64);
        let max_y = bounds.max.y.ceil() as i32;
        if min_x >= max_x || min_z >= max_z || min_y >= max_y {
            return Some(bounds);
        }
        let min_cx = min_x.div_euclid(16);
        let max_cx = (max_x - 1).div_euclid(16);
        let min_cz = min_z.div_euclid(16);
        let max_cz = (max_z - 1).div_euclid(16);
        for cx in min_cx..=max_cx {
            for cz in min_cz..=max_cz {
                let key = pumpkin_util::math::vector2::Vector2::new(cx, cz);
                let chunk = self.level.try_get_chunk(key)?.value().clone();
                let guard = chunk.read().await;
                if matches!(
                    guard.blocks,
                    pumpkin_world::chunk::ChunkBlocks::Homogeneous(0)
                ) {
                    continue;
                }
                let x0 = min_x.max(cx * 16);
                let x1 = max_x.min(cx * 16 + 16);
                let z0 = min_z.max(cz * 16);
                let z1 = max_z.min(cz * 16 + 16);
                for x in x0..x1 {
                    let rx = x.rem_euclid(16);
                    for z in z0..z1 {
                        let rz = z.rem_euclid(16);
                        for y in min_y..max_y {
                            let rel =
                                pumpkin_world::coordinates::ChunkRelativeBlockCoordinates::from(
                                    Vector3::new(rx, y, rz),
                                );
                            let id = guard.blocks.get_block(rel)?;
                            if id == 0 {
                                continue;
                            }
                            let state = pumpkin_world::block::registry::get_state_by_state_id(id)?;
                            if state.is_liquid
                                && f64::from(y + 1) > bounds.min.y
                                && (!allow_water
                                    || pumpkin_world::block::registry::get_block_id_by_state_id(id)
                                        == Some(pumpkin_data::block::Block::LAVA.id))
                            {
                                return None;
                            }
                            let base = BoundingBox::from_block_raw(&BlockPos::new(x, y, z));
                            if pumpkin_world::block::registry::collision_shapes(id)?
                                .iter()
                                .any(|shape| {
                                    bounds.intersects(
                                        &base.offset(BoundingBox::new_array(shape.min, shape.max)),
                                    )
                                })
                            {
                                return None;
                            }
                        }
                    }
                }
            }
        }
        Some(bounds)
    }

    pub(crate) async fn spawn_checked_mob(
        self: &Arc<Self>,
        kind: EntityType,
        point: Vector3<f64>,
        source: MobSource,
    ) -> bool {
        self.spawn_checked_member(kind, point, source)
            .await
            .is_some()
    }

    pub(crate) async fn spawn_checked_member(
        self: &Arc<Self>,
        kind: EntityType,
        point: Vector3<f64>,
        source: MobSource,
    ) -> Option<(uuid::Uuid, f32)> {
        if hostile(kind.resource_name) && self.current_difficulty() == Difficulty::Peaceful {
            return None;
        }
        if matches!(source, MobSource::Natural { limit: 0, .. }) {
            return None;
        }
        let allow_water = (matches!(source, MobSource::Structure)
            && matches!(
                kind.resource_name,
                "guardian" | "elder_guardian" | "drowned"
            ))
            || kind == EntityType::IRON_GOLEM
            || matches!(
                source,
                MobSource::Village(_)
                    | MobSource::Natural {
                        category: SpawnCategory::WaterCreatures | SpawnCategory::WaterAmbient,
                        ..
                    }
            );
        let Some(bounds) = self.spawn_space(kind, point, allow_water).await else {
            return None;
        };
        let cfg = &pumpkin_config::advanced_config().spawner;
        let candidate = mob::from_type(kind, point, self).await;
        let Some(m) = candidate.mob() else {
            return None;
        };
        let spawner = if let MobSource::Spawner(at) = source {
            if !crate::entity::ai::path::loaded_state(self, at)
                .await
                .and_then(pumpkin_data::block::Block::from_state_id)
                .is_some_and(|b| b.name == "spawner")
            {
                return None;
            }
            m.from_spawner
                .store(true, std::sync::atomic::Ordering::Relaxed);
            Some(at.0.to_f64().add_raw(0.5, 0.5, 0.5))
        } else {
            None
        };
        {
            let players = self.players.read().await;
            let mut active = players.values().filter(|p| active_player(p));
            if active
                .clone()
                .any(|p| bounds.intersects(&p.get_entity().bounding_box.load()))
            {
                return None;
            }
            if let Some(center) = spawner
                && !active.clone().any(|p| {
                    p.position().squared_distance_to_vec(center)
                        < f64::from(cfg.required_player_range).powi(2)
                })
            {
                return None;
            }
            if matches!(source, MobSource::Natural { .. })
                && (active
                    .clone()
                    .any(|p| p.position().squared_distance_to_vec(point) < 576.)
                    || !active.any(|p| p.position().squared_distance_to_vec(point) <= 16384.))
            {
                return None;
            }
        }
        {
            // Check counts against the live registry in the same critical section as insertion.
            let mut entities = self.entities.write().await;
            if entities.contains_key(&candidate.get_entity().entity_uuid)
                || !Self::can_admit(&entities, candidate.as_ref(), None)
            {
                return None;
            }
            let mut count = 0usize;
            let mut villagers = 0usize;
            for other in entities.values().filter(|o| live_mob(o.as_ref())) {
                let e = other.get_entity();
                if bounds.intersects(&e.bounding_box.load()) {
                    return None;
                }
                match source {
                    MobSource::Natural { category, limit }
                        if in_category(e.entity_type.resource_name, category) =>
                    {
                        count += 1;
                        if count >= limit {
                            return None;
                        }
                    }
                    MobSource::Spawner(at) if e.entity_type == kind => {
                        let r = f64::from(cfg.spawn_range);
                        if BoundingBox::from_block_raw(&at)
                            .expand(r, r, r)
                            .intersects(&e.bounding_box.load())
                        {
                            count += 1;
                            if count >= cfg.max_nearby_entities as usize {
                                return None;
                            }
                        }
                    }
                    MobSource::Village(center)
                        if e.entity_type == EntityType::VILLAGER
                            && e.pos.load().squared_distance_to_vec(center) <= 256. =>
                    {
                        villagers += 1;
                    }
                    MobSource::Village(center)
                        if e.entity_type == EntityType::IRON_GOLEM
                            && e.pos.load().squared_distance_to_vec(center) <= 576. =>
                    {
                        return None;
                    }
                    _ => {}
                }
            }
            if matches!(source, MobSource::Village(_)) && villagers < 3 {
                return None;
            }
            if let MobSource::Spawner(at) = source {
                let Ok(all) = self.spawners.try_lock() else {
                    return None;
                };
                if cfg.max_nearby_entities == 0
                    || !all
                        .get(&at)
                        .is_some_and(|s| s.kind == kind.resource_name && s.delay == 0)
                {
                    return None;
                }
                entities.insert(candidate.get_entity().entity_uuid, candidate.clone());
            } else {
                entities.insert(candidate.get_entity().entity_uuid, candidate.clone());
            }
        }
        self.publish_spawn(candidate.as_ref()).await;
        Some((
            candidate.get_entity().entity_uuid,
            candidate
                .get_living_entity()
                .map_or(0., |l| l.health.load()),
        ))
    }

    pub async fn configure_spawner(&self, p: BlockPos, t: EntityType) {
        let spawner = Spawner {
            pos: [p.0.x, p.0.y, p.0.z],
            kind: t.resource_name.into(),
            delay: 20,
        };
        let packet = spawner.packet(p);
        self.spawners.lock().await.insert(p, spawner);
        self.broadcast_packet_all(&packet).await;
    }
    pub async fn save_spawners(&self) -> io::Result<()> {
        let path = self.level.root().join(FILE);
        let all = self.spawners.lock().await;
        if all.is_empty() && !path.exists() {
            return Ok(());
        }
        let bytes = serde_json::to_vec(&all.values().collect::<Vec<_>>())?;
        drop(all);
        pumpkin_world::data::write_bytes_atomic(&path, &bytes)
    }
    pub async fn tick_spawners(self: &Arc<Self>) {
        use rand::Rng;
        let cfg = &pumpkin_config::advanced_config().spawner;
        let tick_rate = pumpkin_config::advanced_config()
            .performance
            .mob_spawner_tick_rate as i16;
        let players: Vec<_> = {
            if self.spawners.lock().await.is_empty() {
                return;
            }
            self.players
                .read()
                .await
                .values()
                .filter(|p| active_player(p))
                .map(|p| p.position())
                .collect()
        };
        if players.is_empty() {
            return;
        }
        let next_delay = || {
            if cfg.max_spawn_delay == cfg.min_spawn_delay {
                cfg.min_spawn_delay
            } else {
                rand::thread_rng().gen_range(cfg.min_spawn_delay..cfg.max_spawn_delay)
            }
        };
        let req_range_sq = f64::from(cfg.required_player_range).powi(2);
        let mut ready = vec![];
        for (&pos, s) in self.spawners.lock().await.iter_mut() {
            let center = pos.0.to_f64().add_raw(0.5, 0.5, 0.5);
            if !players
                .iter()
                .any(|p| p.squared_distance_to_vec(center) < req_range_sq)
            {
                continue;
            }
            if s.delay == -1 {
                s.delay = next_delay();
            }
            if s.delay > 0 {
                s.delay = (s.delay - tick_rate).max(0);
                continue;
            }
            ready.push((pos, s.kind.clone()));
        }
        let difficulty = self.current_difficulty();
        let ready: Vec<_> = ready
            .into_iter()
            .filter_map(|(pos, name)| {
                let kind = mob_kind(&name)?;
                let is_hostile = hostile(&name);
                if is_hostile && difficulty == Difficulty::Peaceful {
                    return None;
                }
                Some((pos, name, kind, is_hostile))
            })
            .collect();
        if ready.is_empty() {
            return;
        }
        let mut kinds = Vec::new();
        for &(_, _, kind, _) in &ready {
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
        // Snapshot live mob positions only for the species present in ready spawners.
        // Cross-species collision checks still inspect all live mobs in spawn_checked_mob.
        let mut live_mobs: Vec<(
            EntityType,
            pumpkin_util::math::vector3::Vector3<f64>,
            BoundingBox,
        )> = {
            let entities = self.entities.read().await;
            let mut mobs = Vec::new();
            for &kind in &kinds {
                for e in entities.of_type(kind) {
                    if live_mob(e.as_ref()) {
                        mobs.push((
                            kind,
                            e.get_entity().pos.load(),
                            e.get_entity().bounding_box.load(),
                        ));
                    }
                }
            }
            mobs
        };
        let ignore_light = pumpkin_config::advanced_config()
            .entities
            .spawner_ignore_light_level;
        for (pos, name, kind, hostile) in ready {
            if !crate::entity::ai::path::loaded_state(self, pos)
                .await
                .and_then(pumpkin_data::block::Block::from_state_id)
                .is_some_and(|b| b.name == "spawner")
            {
                continue;
            }
            let r = f64::from(cfg.spawn_range);
            let area = BoundingBox::from_block_raw(&pos).expand(r, r, r);
            let near: Vec<_> = live_mobs
                .iter()
                .filter(|(t, _, bounds)| *t == kind && area.intersects(bounds))
                .map(|(_, v, _)| *v)
                .collect();
            let mut count = near.len();
            let mut occupied = near;
            let mut spawned = false;
            for _ in 0..cfg.spawn_count {
                if count >= cfg.max_nearby_entities as usize {
                    break;
                }
                let offset =
                    || (rand::random::<f64>() - rand::random::<f64>()) * f64::from(cfg.spawn_range);
                let point = pos.0.to_f64().add_raw(
                    0.5 + offset(),
                    f64::from(rand::thread_rng().gen_range(-1..=1)),
                    0.5 + offset(),
                );
                let p = BlockPos::new(
                    point.x.floor() as i32,
                    point.y as i32,
                    point.z.floor() as i32,
                );
                if occupied
                    .iter()
                    .chain(players.iter())
                    .any(|v| v.squared_distance_to_vec(point) < 1.)
                {
                    continue;
                }
                if self
                    .spawn_space(kind, point, kind == EntityType::IRON_GOLEM)
                    .await
                    .is_none()
                {
                    continue;
                }
                if hostile
                    && !ignore_light
                    && matches!(
                        name.as_str(),
                        "zombie"
                            | "skeleton"
                            | "creeper"
                            | "spider"
                            | "cave_spider"
                            | "witch"
                            | "enderman"
                            | "zombie_villager"
                    )
                    && (crate::block::blocks::frosted_ice::sky_light_at_least(self, p, 8).await
                        || crate::block::blocks::frosted_ice::block_light_at_least(self, p, 1)
                            .await)
                {
                    continue;
                }
                let ev = crate::plugin::emit(crate::plugin::gameplay::SpawnerSpawnEvent {
                    spawner: pos,
                    kind: kind.resource_name,
                    position: point,
                    cancelled: false,
                })
                .await;
                if ev.cancelled {
                    continue;
                }
                if !self
                    .spawn_checked_mob(kind, point, MobSource::Spawner(pos))
                    .await
                {
                    // A full chunk must not suppress attempts across the boundary.
                    continue;
                }
                live_mobs.push((
                    kind,
                    point,
                    BoundingBox::new_from_pos(
                        point.x,
                        point.y,
                        point.z,
                        &EntityDimensions {
                            width: kind.dimension[0],
                            height: kind.dimension[1],
                        },
                    ),
                ));
                occupied.push(point);
                count += 1;
                spawned = true;
            }
            if spawned || count >= cfg.max_nearby_entities as usize {
                let packet = {
                    let mut all = self.spawners.lock().await;
                    let Some(s) = all.get_mut(&pos) else {
                        continue;
                    };
                    if s.kind != name || s.delay != 0 {
                        continue;
                    }
                    s.delay = next_delay();
                    s.packet(pos)
                };
                self.broadcast_packet_all(&packet).await;
                if spawned {
                    self.broadcast_packet_all(&CWorldEvent::new(2004, pos, 0, false))
                        .await;
                }
            }
        }
    }
}
impl Player {
    pub async fn send_spawners(&self, x: i32, z: i32) {
        let w = self.world().await;
        let packets: Vec<_> = w
            .spawners
            .lock()
            .await
            .iter()
            .filter(|(pos, _)| pos.0.x >> 4 == x && pos.0.z >> 4 == z)
            .map(|(p, s)| s.packet(*p))
            .collect();
        for packet in packets {
            self.client.send_packet_now(&packet).await;
        }
    }
}

impl World {
    /// One bounded surface attempt per category, never generate chunks for spawning.
    pub(crate) async fn natural_spawns(
        self: &Arc<Self>,
        tick: i64,
        players: &[Arc<Player>],
        entities: &[Arc<dyn crate::entity::EntityBase>],
    ) {
        if !self
            .gamerules
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .do_mob_spawning
        {
            return;
        }
        let cfg = pumpkin_config::advanced_config();
        let perf = &cfg.performance;
        let range = perf
            .mob_spawn_range
            .min(u32::from(
                pumpkin_config::BASIC_CONFIG.simulation_distance.get(),
            ))
            .min(8) as i32
            * 16;
        if range == 0 {
            return;
        }
        let difficulty = self.current_difficulty();
        let categories = [
            (
                SpawnCategory::Animals,
                perf.spawn_animals,
                cfg.ticks_per.animal_spawns,
                cfg.spawn_limits.animals,
            ),
            (
                SpawnCategory::Monsters,
                perf.spawn_monsters,
                cfg.ticks_per.monster_spawns,
                cfg.spawn_limits.monsters,
            ),
            (
                SpawnCategory::WaterCreatures,
                perf.spawn_water_animals,
                cfg.ticks_per.water_spawns,
                cfg.spawn_limits.water_animals,
            ),
            (
                SpawnCategory::WaterAmbient,
                perf.spawn_water_animals,
                cfg.ticks_per.water_spawns,
                cfg.spawn_limits.water_ambient,
            ),
            (
                SpawnCategory::Ambient,
                perf.spawn_ambient,
                cfg.ticks_per.ambient_spawns,
                cfg.spawn_limits.ambient,
            ),
        ];
        if !categories
            .iter()
            .any(|&(category, enabled, interval, limit)| {
                enabled
                    && interval > 0
                    && limit > 0
                    && tick % i64::from(interval) == 0
                    && !(category == SpawnCategory::Monsters && difficulty == Difficulty::Peaceful)
            })
        {
            return;
        }
        let players: Vec<_> = players.iter().filter(|p| active_player(p)).collect();
        if players.is_empty() {
            return;
        }
        let mut moon: Option<f32> = None;
        for (category, enabled, interval, limit) in categories {
            if !enabled || interval == 0 || limit == 0 || tick % i64::from(interval) != 0 {
                continue;
            }
            if category == SpawnCategory::Monsters && difficulty == Difficulty::Peaceful {
                continue;
            }
            if entities
                .iter()
                .filter(|e| {
                    live_mob(e.as_ref())
                        && in_category(e.get_entity().entity_type.resource_name, category)
                })
                .take(limit)
                .count()
                >= limit
            {
                continue;
            }
            let player = &players[rand::random::<u32>() as usize % players.len()];
            let origin = player.position();
            let offset = || i32::from(rand::random::<u16>()) % (2 * range + 1) - range;
            let x = origin.x.floor() as i32 + offset();
            let z = origin.z.floor() as i32 + offset();
            let chunk_key = pumpkin_util::math::vector2::Vector2::new(x >> 4, z >> 4);
            if !player
                .watched_section
                .load()
                .is_within_distance(chunk_key.x, chunk_key.z)
            {
                continue;
            }
            let Some(chunk) = self
                .level
                .try_get_chunk(chunk_key)
                .map(|c| c.value().clone())
            else {
                continue;
            };
            let base = origin.y.floor() as i32;
            let min_y = (base - 16).max(-64);
            let max_y = (base + 16).min(318);
            if min_y > max_y {
                continue;
            }
            let rx = x.rem_euclid(16);
            let rz = z.rem_euclid(16);
            if matches!(
                category,
                SpawnCategory::WaterCreatures | SpawnCategory::WaterAmbient
            ) {
                let water_y = {
                    let guard = chunk.read().await;
                    let mut hit = None;
                    let top = max_y.min(63);
                    match &guard.blocks {
                        pumpkin_world::chunk::ChunkBlocks::Homogeneous(id) => {
                            if min_y <= top
                                && pumpkin_world::block::registry::get_block_id_by_state_id(*id)
                                    == Some(pumpkin_data::block::Block::WATER.id)
                            {
                                hit = Some(top);
                            }
                        }
                        pumpkin_world::chunk::ChunkBlocks::Subchunks(_) => {
                            for y in (min_y..=top).rev() {
                                let rel =
                                    pumpkin_world::coordinates::ChunkRelativeBlockCoordinates::from(
                                        Vector3::new(rx, y, rz),
                                    );
                                let Some(id) = guard.blocks.get_block(rel) else {
                                    continue;
                                };
                                if pumpkin_world::block::registry::get_block_id_by_state_id(id)
                                    == Some(pumpkin_data::block::Block::WATER.id)
                                {
                                    let above_ok = y + 1 < 320
                                        && guard
                                            .blocks
                                            .get_block(
                                                pumpkin_world::coordinates::ChunkRelativeBlockCoordinates::from(
                                                    Vector3::new(rx, y + 1, rz),
                                                ),
                                            )
                                            .is_some_and(|aid| {
                                                aid == 0
                                                    || pumpkin_world::block::registry::get_block_id_by_state_id(aid)
                                                        == Some(pumpkin_data::block::Block::WATER.id)
                                            });
                                    if above_ok {
                                        hit = Some(y);
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    hit
                };
                let Some(y) = water_y else {
                    continue;
                };
                let spawn_cell = BlockPos::new(x, y, z);
                let point = spawn_cell.0.to_f64().add_raw(0.5, 0., 0.5);
                let info = &self.level.level_info;
                let (sx, sz) = self
                    .custom_spawn
                    .load()
                    .map_or((info.spawn_x, info.spawn_z), |(pos, _)| (pos.0.x, pos.0.z));
                if (point.x - f64::from(sx)).powi(2) + (point.z - f64::from(sz)).powi(2) < 576.
                    || origin.squared_distance_to_vec(point) > 16384.
                    || players
                        .iter()
                        .any(|p| p.position().squared_distance_to_vec(point) < 576.)
                    || entities.iter().any(|e| {
                        live_mob(e.as_ref())
                            && e.get_entity().pos.load().squared_distance_to_vec(point) < 2.
                    })
                {
                    continue;
                }
                let biome = self.biome_name_at(spawn_cell).await;
                let Some(species) =
                    pick_water_species(biome, y, category == SpawnCategory::WaterAmbient)
                else {
                    continue;
                };
                if species == "glow_squid"
                    && crate::block::blocks::frosted_ice::block_light_at_least(self, spawn_cell, 1)
                        .await
                {
                    continue;
                }
                if let Some(kind) = EntityType::from_name(species) {
                    self.spawn_checked_mob(kind, point, MobSource::Natural { category, limit })
                        .await;
                }
                continue;
            }
            if category == SpawnCategory::Ambient {
                let cave_y = {
                    let guard = chunk.read().await;
                    let mut hit = None;
                    if !matches!(
                        guard.blocks,
                        pumpkin_world::chunk::ChunkBlocks::Homogeneous(_)
                    ) {
                        for y in (min_y..=max_y.min(62)).rev() {
                            let rel =
                                pumpkin_world::coordinates::ChunkRelativeBlockCoordinates::from(
                                    Vector3::new(rx, y, rz),
                                );
                            if guard.blocks.get_block(rel) != Some(0) {
                                continue;
                            }
                            let above = guard.blocks.get_block(
                                pumpkin_world::coordinates::ChunkRelativeBlockCoordinates::from(
                                    Vector3::new(rx, y + 1, rz),
                                ),
                            );
                            if above.is_some_and(is_spawnable_surface) {
                                hit = Some(y);
                                break;
                            }
                        }
                    }
                    hit
                };
                let Some(y) = cave_y else {
                    continue;
                };
                let spawn_cell = BlockPos::new(x, y, z);
                let point = spawn_cell.0.to_f64().add_raw(0.5, 0., 0.5);
                let info = &self.level.level_info;
                let (sx, sz) = self
                    .custom_spawn
                    .load()
                    .map_or((info.spawn_x, info.spawn_z), |(pos, _)| (pos.0.x, pos.0.z));
                if (point.x - f64::from(sx)).powi(2) + (point.z - f64::from(sz)).powi(2) < 576.
                    || origin.squared_distance_to_vec(point) > 16384.
                    || players
                        .iter()
                        .any(|p| p.position().squared_distance_to_vec(point) < 576.)
                    || entities.iter().any(|e| {
                        live_mob(e.as_ref())
                            && e.get_entity().pos.load().squared_distance_to_vec(point) < 2.
                    })
                {
                    continue;
                }
                let dark =
                    !crate::block::blocks::frosted_ice::block_light_at_least(self, spawn_cell, 1)
                        .await
                        && !crate::block::blocks::frosted_ice::sky_light_at_least(
                            self, spawn_cell, 4,
                        )
                        .await;
                if dark {
                    self.spawn_checked_mob(
                        EntityType::BAT,
                        point,
                        MobSource::Natural { category, limit },
                    )
                    .await;
                }
                continue;
            }
            let passive = category == SpawnCategory::Animals;
            let candidates = {
                let guard = chunk.read().await;
                if matches!(
                    guard.blocks,
                    pumpkin_world::chunk::ChunkBlocks::Homogeneous(_)
                ) {
                    Vec::new()
                } else {
                    let blocks_sky = |id: u16| {
                        id != 0
                            && (pumpkin_world::block::registry::get_opacity_by_state_id(id) > 0
                                || (pumpkin_world::block::registry::get_face_occlusion_by_state_id(
                                    id,
                                ) & (pumpkin_world::block::registry::LIGHT_FACE_POS_Y
                                    | pumpkin_world::block::registry::LIGHT_FACE_NEG_Y))
                                    != 0)
                    };
                    let col_offset = (rz as usize) * 16 + (rx as usize);
                    let mut sky_blocked = false;
                    let sky_min = max_y + 1;
                    let mut y = 319i32;
                    while y >= sky_min {
                        let abs_y = pumpkin_world::coordinates::Height::from(y).get_absolute();
                        let sec = usize::from(abs_y >> 4);
                        let local_top = usize::from(abs_y & 15);
                        let sec_bottom = (y - local_top as i32).max(sky_min);
                        if sec < pumpkin_world::chunk::SUBCHUNKS_COUNT {
                            match guard.blocks.subchunk(sec) {
                                pumpkin_world::chunk::SubchunkRef::Homogeneous(id) => {
                                    if blocks_sky(id) {
                                        sky_blocked = true;
                                        break;
                                    }
                                }
                                pumpkin_world::chunk::SubchunkRef::Heterogeneous(blocks) => {
                                    let count = (y - sec_bottom) as usize;
                                    for step in 0..=count {
                                        let ly = local_top - step;
                                        let id = blocks
                                            [ly * pumpkin_world::chunk::CHUNK_AREA + col_offset];
                                        if blocks_sky(id) {
                                            sky_blocked = true;
                                            break;
                                        }
                                    }
                                    if sky_blocked {
                                        break;
                                    }
                                }
                            }
                        }
                        y = sec_bottom - 1;
                    }
                    let mut air = 0u8;
                    let mut found = Vec::new();
                    let mut y = max_y;
                    while y >= min_y {
                        let abs_y = pumpkin_world::coordinates::Height::from(y).get_absolute();
                        let sec = usize::from(abs_y >> 4);
                        if sec >= pumpkin_world::chunk::SUBCHUNKS_COUNT {
                            break;
                        }
                        let local_top = usize::from(abs_y & 15);
                        let sec_bottom = (y - local_top as i32).max(min_y);
                        match guard.blocks.subchunk(sec) {
                            pumpkin_world::chunk::SubchunkRef::Homogeneous(0) => {
                                let len = (y - sec_bottom + 1) as u8;
                                air = air.saturating_add(len);
                            }
                            pumpkin_world::chunk::SubchunkRef::Homogeneous(id) => {
                                let open_sky = !sky_blocked;
                                if blocks_sky(id) {
                                    sky_blocked = true;
                                }
                                if air >= 2 && is_spawnable_surface(id) {
                                    found.push((y, id, open_sky));
                                }
                                air = 0;
                            }
                            pumpkin_world::chunk::SubchunkRef::Heterogeneous(blocks) => {
                                let count = (y - sec_bottom) as usize;
                                for step in 0..=count {
                                    let cur_y = y - step as i32;
                                    let ly = local_top - step;
                                    let id =
                                        blocks[ly * pumpkin_world::chunk::CHUNK_AREA + col_offset];
                                    if id == 0 {
                                        air = air.saturating_add(1);
                                        continue;
                                    }
                                    let open_sky = !sky_blocked;
                                    if blocks_sky(id) {
                                        sky_blocked = true;
                                    }
                                    if air < 2 {
                                        air = 0;
                                        continue;
                                    }
                                    air = 0;
                                    if is_spawnable_surface(id) {
                                        found.push((cur_y, id, open_sky));
                                    }
                                }
                            }
                        }
                        y = sec_bottom - 1;
                    }
                    found
                }
            };
            for (y, floor_id, open_sky) in candidates {
                let Some(block) = pumpkin_world::block::registry::get_block_by_state_id(floor_id)
                else {
                    continue;
                };
                let spawn_cell = BlockPos::new(x, y + 1, z);
                let point = spawn_cell.0.to_f64().add_raw(0.5, 0., 0.5);
                let info = &self.level.level_info;
                let (sx, sz) = self
                    .custom_spawn
                    .load()
                    .map_or((info.spawn_x, info.spawn_z), |(pos, _)| (pos.0.x, pos.0.z));
                if (point.x - f64::from(sx)).powi(2) + (point.z - f64::from(sz)).powi(2) < 576.
                    || origin.squared_distance_to_vec(point) > 16384.
                    || players
                        .iter()
                        .any(|p| p.position().squared_distance_to_vec(point) < 576.)
                    || entities.iter().any(|e| {
                        live_mob(e.as_ref())
                            && e.get_entity().pos.load().squared_distance_to_vec(point) < 2.
                    })
                {
                    continue;
                }
                let biome = self.biome_name_at(spawn_cell).await;
                let outside = !matches!(
                    self.dimension_type,
                    pumpkin_registry::DimensionType::Overworld
                );
                let species = if outside {
                    if passive {
                        continue;
                    }
                    match self.dimension_type {
                        pumpkin_registry::DimensionType::TheEnd
                            if block.id == pumpkin_data::block::Block::END_STONE.id =>
                        {
                            Some("enderman")
                        }
                        pumpkin_registry::DimensionType::TheNether if y < 126 => match biome
                            .trim_start_matches("minecraft:")
                        {
                            "warped_forest" => Some("enderman"),
                            "crimson_forest" => pick_weighted(&[("piglin", 6), ("hoglin", 4)]),
                            "basalt_deltas" => Some("magma_cube"),
                            "soul_sand_valley" => pick_weighted(&[("skeleton", 5), ("ghast", 1)]),
                            _ => pick_weighted(&[
                                ("zombified_piglin", 10),
                                ("piglin", 3),
                                ("ghast", 1),
                                ("magma_cube", 2),
                            ]),
                        },
                        _ => None,
                    }
                } else if passive {
                    pick_passive_species(biome, block.name)
                } else {
                    let brightness = match moon {
                        Some(v) => v,
                        None => {
                            let v = self.moon_brightness().await;
                            moon = Some(v);
                            v
                        }
                    };
                    pick_hostile_species(biome, spawn_cell.0.y, open_sky, brightness)
                };
                let Some(species) = species else {
                    continue;
                };
                let light_ok = if outside {
                    !crate::block::blocks::frosted_ice::block_light_at_least(self, spawn_cell, 12)
                        .await
                } else if passive {
                    crate::block::blocks::frosted_ice::light_at_least(self, spawn_cell, 9).await
                } else if species == "slime" {
                    !crate::block::blocks::frosted_ice::sky_light_at_least(self, spawn_cell, 8)
                        .await
                        && !crate::block::blocks::frosted_ice::block_light_at_least(
                            self, spawn_cell, 8,
                        )
                        .await
                } else {
                    !crate::block::blocks::frosted_ice::sky_light_at_least(self, spawn_cell, 8)
                        .await
                        && !crate::block::blocks::frosted_ice::block_light_at_least(
                            self, spawn_cell, 1,
                        )
                        .await
                };
                if !light_ok {
                    continue;
                }
                if let Some(kind) = EntityType::from_name(species) {
                    self.spawn_checked_mob(kind, point, MobSource::Natural { category, limit })
                        .await;
                }
                break;
            }
        }
    }
}

pub(crate) fn mob_kind(name: &str) -> Option<EntityType> {
    EntityType::from_name(name)
        .filter(|e| e.max_health.is_some() && !matches!(e.resource_name, "player" | "armor_stand"))
}
pub(crate) fn placed_kind(stack: &pumpkin_world::item::ItemStack) -> Option<EntityType> {
    if stack.item.id != pumpkin_data::item::Item::SPAWNER.id {
        return None;
    }
    let (_, data) = stack.patch.added.iter().find(|(id, _)| *id == 6)?;
    let [8, hi, lo, text @ ..] = data.as_slice() else {
        return None;
    };
    if text.len() != usize::from(u16::from_be_bytes([*hi, *lo])) {
        return None;
    }
    mob_kind(std::str::from_utf8(text).ok()?.strip_suffix(" Spawner")?)
}
