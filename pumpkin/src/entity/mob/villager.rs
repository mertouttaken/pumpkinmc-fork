use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
};

mod gossip;
use super::trades::Trade;
use gossip::Gossip;
use pumpkin_data::entity::EntityType;
use pumpkin_protocol::{
    client::play::{MetaDataType, Metadata},
    codec::var_int::VarInt,
};
use pumpkin_util::math::vector3::Vector3;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const VILLAGERS_FILE: &str = "pumpkin-villagers-v1.json";

use crate::{entity::player::Player, world::World};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum VillagerBiome {
    Desert,
    Jungle,
    #[default]
    Plains,
    Savanna,
    Snow,
    Swamp,
    Taiga,
}

impl VillagerBiome {
    pub const fn protocol_id(self) -> i32 {
        match self {
            Self::Desert => 0,
            Self::Jungle => 1,
            Self::Plains => 2,
            Self::Savanna => 3,
            Self::Snow => 4,
            Self::Swamp => 5,
            Self::Taiga => 6,
        }
    }

    pub const fn boat_item(self) -> &'static str {
        match self {
            Self::Plains => "oak_boat",
            Self::Taiga | Self::Snow => "spruce_boat",
            Self::Savanna => "acacia_boat",
            Self::Desert => "jungle_boat",
            Self::Jungle => "jungle_boat",
            Self::Swamp => "dark_oak_boat",
        }
    }

    pub fn from_biome_name(name: &str) -> Self {
        match name.trim_start_matches("minecraft:") {
            "desert" | "badlands" | "eroded_badlands" | "wooded_badlands" => Self::Desert,
            "jungle" | "bamboo_jungle" | "sparse_jungle" => Self::Jungle,
            "savanna" | "savanna_plateau" | "windswept_savanna" => Self::Savanna,
            "snowy_plains" | "snowy_taiga" | "snowy_beach" | "snowy_slopes" | "ice_spikes"
            | "frozen_peaks" | "jagged_peaks" | "grove" | "frozen_river" | "frozen_ocean"
            | "deep_frozen_ocean" => Self::Snow,
            "swamp" | "mangrove_swamp" => Self::Swamp,
            "taiga" | "old_growth_pine_taiga" | "old_growth_spruce_taiga" => Self::Taiga,
            _ => Self::Plains,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Profession {
    Farmer,
    Librarian,
    Armorer,
    Weaponsmith,
    Toolsmith,
    Cleric,
    Butcher,
    Shepherd,
    Fletcher,
    Cartographer,
    Mason,
    Fisherman,
    Leatherworker,
}

impl Profession {
    pub fn from_workstation(block_name: &str) -> Option<Self> {
        Some(match block_name {
            "composter" => Self::Farmer,
            "lectern" => Self::Librarian,
            "blast_furnace" => Self::Armorer,
            "grindstone" => Self::Weaponsmith,
            "smithing_table" => Self::Toolsmith,
            "brewing_stand" => Self::Cleric,
            "smoker" => Self::Butcher,
            "loom" => Self::Shepherd,
            "fletching_table" => Self::Fletcher,
            "cartography_table" => Self::Cartographer,
            "stonecutter" => Self::Mason,
            "barrel" => Self::Fisherman,
            "cauldron" | "water_cauldron" | "lava_cauldron" | "powder_snow_cauldron" => {
                Self::Leatherworker
            }
            _ => return None,
        })
    }

    pub const fn protocol_id(self) -> i32 {
        match self {
            Self::Armorer => 1,
            Self::Butcher => 2,
            Self::Cartographer => 3,
            Self::Cleric => 4,
            Self::Farmer => 5,
            Self::Fisherman => 6,
            Self::Fletcher => 7,
            Self::Leatherworker => 8,
            Self::Librarian => 9,
            Self::Mason => 10,
            Self::Shepherd => 12,
            Self::Toolsmith => 13,
            Self::Weaponsmith => 14,
        }
    }

    pub fn from_entity_id(id: i32) -> Self {
        const ALL: [Profession; 13] = [
            Profession::Farmer,
            Profession::Librarian,
            Profession::Armorer,
            Profession::Weaponsmith,
            Profession::Toolsmith,
            Profession::Cleric,
            Profession::Butcher,
            Profession::Shepherd,
            Profession::Fletcher,
            Profession::Cartographer,
            Profession::Mason,
            Profession::Fisherman,
            Profession::Leatherworker,
        ];
        ALL[id.unsigned_abs() as usize % ALL.len()]
    }
}

/// Probe only loaded blocks, preferring the nearest workstation.
pub(crate) async fn workstation(
    world: &World,
    center: pumpkin_util::math::position::BlockPos,
) -> Option<Profession> {
    let mut nearest = None;
    let mut best = i32::MAX;
    for dy in -1..=2 {
        for dx in -5..=5 {
            for dz in -5..=5 {
                let distance = dx * dx + dy * dy + dz * dz;
                if distance >= best {
                    continue;
                }
                let check = center.offset(Vector3::new(dx, dy, dz));
                if let Some(prof) = crate::entity::ai::path::loaded_state(world, check)
                    .await
                    .and_then(pumpkin_data::block::Block::from_state_id)
                    .and_then(|block| Profession::from_workstation(block.name))
                {
                    best = distance;
                    nearest = Some(prof);
                }
            }
        }
    }
    nearest
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VillagerRecord {
    pub profession: Profession,
    #[serde(default)]
    unassigned: bool,
    pub xp: u32,
    pub uses: Vec<i32>,
    #[serde(default)]
    pub demand: Vec<i32>,
    #[serde(default)]
    pub restock_window: Option<i64>,
    #[serde(default)]
    cured_by: Option<Uuid>,
    #[serde(default)]
    trading: HashMap<Uuid, u8>,
    #[serde(default)]
    simple_uses: Vec<i32>,
    #[serde(default)]
    gossip: HashMap<Uuid, Gossip>,
    #[serde(default)]
    boat: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    biome: Option<VillagerBiome>,
}

#[derive(Default)]
pub struct VillagerManager {
    root: std::path::PathBuf,
    load_failed: bool,
    pub villagers: HashMap<Uuid, VillagerRecord>,
    pub last_restock_window: i64,
    retry_ticks: u8,
    gossip_dirty: bool,
}

impl VillagerManager {
    pub fn unavailable() -> Self {
        Self {
            load_failed: true,
            ..Self::default()
        }
    }

    pub fn available(&self) -> bool {
        !self.load_failed
    }

    fn path(world_path: &Path) -> PathBuf {
        world_path.join(VILLAGERS_FILE)
    }

    pub fn load(world_path: &Path) -> io::Result<Self> {
        let path = Self::path(world_path);
        let raw = match fs::read_to_string(&path) {
            Ok(data) => data,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                return Ok(Self {
                    root: world_path.to_owned(),
                    last_restock_window: -1,
                    ..Self::default()
                });
            }
            Err(err) => return Err(err),
        };
        let villagers: HashMap<Uuid, VillagerRecord> = serde_json::from_str(&raw)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        Ok(Self {
            root: world_path.to_owned(),
            villagers,
            last_restock_window: -1,
            load_failed: false,
            retry_ticks: 0,
            gossip_dirty: false,
        })
    }

    pub fn save(&self, world_path: &Path) -> io::Result<()> {
        if self.load_failed {
            return Err(io::Error::other(
                "Refusing to overwrite unreadable villager data",
            ));
        }
        fs::create_dir_all(world_path)?;
        let data = serde_json::to_vec_pretty(&self.villagers).map_err(io::Error::other)?;
        let path = Self::path(world_path);
        pumpkin_world::data::write_bytes_atomic(&path, &data)
    }

    pub fn level_for_xp(xp: u32) -> u8 {
        match xp {
            0..=9 => 1,
            10..=69 => 2,
            70..=149 => 3,
            150..=249 => 4,
            _ => 5,
        }
    }

    fn fresh(&self, profession: Profession) -> VillagerRecord {
        VillagerRecord {
            profession,
            unassigned: false,
            xp: 0,
            uses: vec![],
            demand: vec![],
            restock_window: Some(self.last_restock_window),
            cured_by: None,
            trading: HashMap::new(),
            simple_uses: vec![],
            gossip: HashMap::new(),
            boat: None,
            biome: None,
        }
    }

    pub(crate) fn register_cure(
        &mut self,
        uuid: Uuid,
        player: Uuid,
        biome: VillagerBiome,
        job: Option<Profession>,
    ) -> bool {
        if !self.available() || self.villagers.contains_key(&uuid) {
            return false;
        }
        let mut rec =
            self.fresh(job.unwrap_or_else(|| Profession::from_entity_id(uuid.as_u128() as i32)));
        rec.unassigned = job.is_none();
        rec.biome = Some(biome);
        rec.boat = Some(biome.boat_item().into());
        rec.cured_by = Some(player);
        rec.gossip.entry(player).or_default().positive = 25;
        self.villagers.insert(uuid, rec);
        if let Err(err) = self.save(&self.root) {
            self.villagers.remove(&uuid);
            log::error!("Failed to save cured villager: {err}");
            return false;
        }
        true
    }

    fn snapshot(
        rec: &VillagerRecord,
        uuid: Uuid,
        player: Uuid,
        hero: Option<u8>,
    ) -> (Vec<Trade>, u8, u32, Vec<i32>) {
        let config = pumpkin_config::advanced_config();
        let full = config.mob_ai.villager_professions_and_leveling;
        let (profession, xp, mut uses) = if full {
            (rec.profession, rec.xp, rec.uses.clone())
        } else {
            (Profession::Farmer, 0, rec.simple_uses.clone())
        };
        let level = Self::level_for_xp(xp);
        let demand = if full && config.gameplay.villager_demand_pricing {
            rec.demand.as_slice()
        } else {
            &[]
        };
        let mut offers = profession.offers(level, uuid, demand, rec.biome);
        uses.resize(offers.len(), 0);
        let reputation = if rec.cured_by == Some(player) { 100 } else { 0 }
            + i16::from(rec.trading.get(&player).copied().unwrap_or(0).min(25))
            + rec.gossip.get(&player).copied().unwrap_or_default().score();
        for offer in &mut offers {
            if profession == Profession::Fisherman
                && offer.cost.item.registry_key == "oak_boat"
                && let Some(key) = rec.boat.as_deref().filter(|k| {
                    matches!(
                        *k,
                        "oak_boat"
                            | "spruce_boat"
                            | "jungle_boat"
                            | "acacia_boat"
                            | "dark_oak_boat"
                    )
                })
                && let Some(item) = pumpkin_data::item::Item::from_registry_key(key)
            {
                offer.cost = pumpkin_world::item::ItemStack::new(offer.base, item);
            }
            offer.price_for(reputation, hero);
        }
        (offers, level, xp, uses)
    }

    pub(crate) fn view(
        &self,
        uuid: Uuid,
        player: Uuid,
        hero: Option<u8>,
    ) -> Option<(Vec<Trade>, u8, u32, Vec<i32>)> {
        let rec = self.villagers.get(&uuid)?;
        if rec.unassigned
            && pumpkin_config::advanced_config()
                .mob_ai
                .villager_professions_and_leveling
        {
            return None;
        }
        Some(Self::snapshot(rec, uuid, player, hero))
    }

    pub(crate) fn get_or_init_villager(
        &mut self,
        uuid: Uuid,
        workstation: Option<Profession>,
        biome: VillagerBiome,
        player: Uuid,
        hero: Option<u8>,
    ) -> Option<(Vec<Trade>, u8, u32, Vec<i32>)> {
        let detected_profession =
            workstation.unwrap_or_else(|| Profession::from_entity_id(uuid.as_u128() as i32));
        let fresh = self.fresh(detected_profession);
        let rec = self.villagers.entry(uuid).or_insert(fresh);
        if rec.biome.is_none() {
            self.gossip_dirty = true;
        }
        let origin = *rec.biome.get_or_insert(biome);
        if rec.boat.is_none() {
            rec.boat = Some(origin.boat_item().into());
            self.gossip_dirty = true;
        }
        // A cure does not grant trade XP. Only a completed trade locks the job.
        if rec.cured_by.is_some() && rec.xp == 0 && workstation.is_none() {
            if !rec.unassigned {
                rec.unassigned = true;
                self.gossip_dirty = true;
            }
            return None;
        }
        if rec.xp == 0
            && (rec.unassigned || rec.profession != detected_profession)
            && pumpkin_config::advanced_config()
                .mob_ai
                .villager_professions_and_leveling
        {
            rec.unassigned = false;
            rec.profession = detected_profession;
            self.gossip_dirty = true;
            rec.uses.clear();
            rec.demand.clear();
        }
        Some(Self::snapshot(rec, uuid, player, hero))
    }

    pub(crate) fn record_trade(
        &mut self,
        uuid: Uuid,
        player: Uuid,
        hero: Option<u8>,
        index: usize,
        quoted: &Trade,
    ) -> Option<(Vec<Trade>, u8, u32, Vec<i32>)> {
        let (offers, _, _, mut uses) = self.view(uuid, player, hero)?;
        let rec = self.villagers.get_mut(&uuid)?;
        let actual = offers.get(index)?;
        let used = uses.get_mut(index)?;
        if *used >= actual.limit || !actual.same_as(quoted) {
            return None;
        }
        let before = rec.clone();
        *used += 1;
        if pumpkin_config::advanced_config()
            .mob_ai
            .villager_professions_and_leveling
        {
            rec.uses = uses;
            rec.xp = rec.xp.saturating_add(actual.xp);
        } else {
            rec.simple_uses = uses;
        }
        let score = rec.trading.entry(player).or_default();
        *score = score.saturating_add(2).min(25);
        let out = Self::snapshot(rec, uuid, player, hero);
        if let Err(err) = self.save(&self.root) {
            self.villagers.insert(uuid, before);
            log::error!("Failed to save villager state: {err}");
            return None;
        }
        Some(out)
    }

    /// Vanilla twice-daily restock cycle (morning ~2000 ticks and afternoon ~9000 ticks).
    pub fn maybe_restock(&mut self, day_time: i64) {
        let gameplay = &pumpkin_config::advanced_config().gameplay;
        if !gameplay.villager_restock_enabled {
            return;
        }
        if self.retry_ticks > 0 {
            self.retry_ticks -= 1;
            return;
        }
        let day = day_time.div_euclid(24_000);
        let time_of_day = day_time.rem_euclid(24_000);
        let slot = if time_of_day >= 9_000 {
            day * 2 + 1
        } else if time_of_day >= 2_000 {
            day * 2
        } else {
            return;
        };
        if slot <= self.last_restock_window {
            return;
        }
        let previous = self.last_restock_window;
        self.last_restock_window = slot;
        let mut rollback = Vec::new();
        for (&uuid, rec) in &mut self.villagers {
            if rec.restock_window.is_some_and(|old| old >= slot) {
                continue;
            }
            let days = rec.restock_window.filter(|&old| old >= 0).map_or(0, |old| {
                day.saturating_sub(old.div_euclid(2)).clamp(0, 13) as u8
            });
            let stock = rec.uses.iter().any(|&u| u > 0) || rec.demand.iter().any(|&d| d > 0);
            if !stock && rec.simple_uses.iter().all(|&u| u == 0) && rec.trading.is_empty() {
                rec.restock_window = Some(slot);
                continue;
            }
            rollback.push((uuid, rec.clone()));
            rec.restock_window = Some(slot);
            rec.simple_uses.fill(0);
            rec.trading.retain(|_, score| {
                *score = score.saturating_sub(2 * days);
                *score > 0
            });
            if !stock {
                continue;
            }
            let level = Self::level_for_xp(rec.xp);
            let offers = rec.profession.offers(level, uuid, &[], rec.biome);
            rec.uses.resize(offers.len(), 0);
            rec.demand.resize(offers.len(), 0);
            for (i, offer) in offers.iter().enumerate() {
                let limit = offer.limit.max(0);
                let used = rec.uses[i].clamp(0, limit);
                if gameplay.villager_demand_pricing {
                    rec.demand[i] = rec.demand[i].saturating_add(2 * used - limit);
                } else {
                    rec.demand[i] = 0;
                }
                rec.uses[i] = 0;
            }
        }
        if !rollback.is_empty()
            && let Err(err) = self.save(&self.root)
        {
            self.villagers.extend(rollback);
            self.last_restock_window = previous;
            self.retry_ticks = 100;
            log::error!("Failed to save restocked villagers: {err}");
        }
    }
}

impl World {
    /// Restock trades and check clustered villagers for natural golem spawning.
    pub async fn tick_villages(self: &std::sync::Arc<Self>, players: &[std::sync::Arc<Player>]) {
        let (day_time, age) = {
            let time = self.level_time.lock().await;
            (time.time_of_day, time.world_age)
        };
        self.tick_reputation(age, day_time).await;
        self.villager_trades.lock().await.maybe_restock(day_time);
        // Natural Iron Golem spawning when 3+ villagers cluster without a nearby golem.
        let spawn_enabled = pumpkin_config::advanced_config()
            .gameplay
            .iron_golem_natural_spawning
            && self
                .gamerules
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .do_mob_spawning;
        if spawn_enabled
            && players.iter().any(|p| {
                p.has_client_loaded()
                    && p.living_entity.health.load() > 0.
                    && p.gamemode.load() != pumpkin_util::GameMode::Spectator
            })
            && rand::random::<u8>() % 15 == 0
        {
            let (villager_positions, golem_positions): (Vec<Vector3<f64>>, Vec<Vector3<f64>>) = {
                let entities = self.entities.read().await;
                if entities.villagers().len() < 3 {
                    (Vec::new(), Vec::new())
                } else {
                    let mut v = Vec::with_capacity(entities.villagers().len());
                    for uuid in entities.villagers() {
                        if let Some(ent) = entities.get(uuid)
                            && ent
                                .get_living_entity()
                                .is_some_and(|l| l.health.load() > 0.0)
                        {
                            v.push(ent.get_entity().pos.load());
                        }
                    }
                    let mut g = Vec::with_capacity(entities.iron_golems().len());
                    if v.len() >= 3 {
                        for uuid in entities.iron_golems() {
                            if let Some(ent) = entities.get(uuid)
                                && ent
                                    .get_living_entity()
                                    .is_some_and(|l| l.health.load() > 0.0)
                            {
                                g.push(ent.get_entity().pos.load());
                            }
                        }
                    }
                    (v, g)
                }
            };
            if villager_positions.len() >= 3 {
                for &vp in &villager_positions {
                    let cluster = villager_positions
                        .iter()
                        .filter(|p| p.squared_distance_to_vec(vp) <= 256.0)
                        .count();
                    let has_golem = golem_positions
                        .iter()
                        .any(|gp| gp.squared_distance_to_vec(vp) <= 576.0);
                    if cluster < 3 || has_golem {
                        continue;
                    }
                    // Small groups need a nearby threat. Calm groups need five villagers.
                    let alarm = if cluster < 5 {
                        let threats: Vec<_> = self
                            .entities
                            .read()
                            .await
                            .values()
                            .filter_map(|entity| {
                                let e = entity.get_entity();
                                let range = match e.entity_type.resource_name {
                                    "zombie" | "zombie_villager" | "drowned" | "husk" | "vex" => 8.,
                                    "pillager" | "vindicator" | "evoker" | "ravager"
                                    | "illusioner" => 12.,
                                    _ => return None,
                                };
                                let pos = e.pos.load();
                                (pos.squared_distance_to_vec(vp) <= range * range
                                    && entity
                                        .get_living_entity()
                                        .is_some_and(|l| l.health.load() > 0.))
                                .then_some(pos.add_raw(0., f64::from(e.standing_eye_height), 0.))
                            })
                            .collect();
                        let mut seen = false;
                        for target in threats {
                            if crate::entity::ai::goal::target_goal::visible(
                                self,
                                vp.add_raw(0., 1.62, 0.),
                                target,
                            )
                            .await
                            {
                                seen = true;
                                break;
                            }
                        }
                        seen
                    } else {
                        false
                    };
                    if cluster >= 5 || alarm {
                        // Vanilla 10-attempt scan inside a 17x13x17 box around the villager,
                        // supporting roofed and water-stream Skyblock iron farms without loading chunks.
                        let vy = vp.y.floor() as i32;
                        let min_y = (vy - 6).max(-64);
                        let max_y = (vy + 6).min(316);
                        let golem_passable = |id: u16| -> bool {
                            id == 0
                                || pumpkin_world::block::registry::get_state_by_state_id(id)
                                    .is_some_and(|s| s.air)
                                || pumpkin_world::block::registry::get_block_id_by_state_id(id)
                                    == Some(pumpkin_data::block::Block::WATER.id)
                        };
                        for _ in 0..10 {
                            let dx = i32::from(rand::random::<u8>() % 17) - 8;
                            let dz = i32::from(rand::random::<u8>() % 17) - 8;
                            let gx = vp.x.floor() as i32 + dx;
                            let gz = vp.z.floor() as i32 + dz;
                            let chunk_key = pumpkin_util::math::vector2::Vector2::new(
                                gx.div_euclid(16),
                                gz.div_euclid(16),
                            );
                            if !self.level.is_chunk_watched(&chunk_key) {
                                continue;
                            }
                            let Some(chunk) = self
                                .level
                                .try_get_chunk(chunk_key)
                                .map(|c| c.value().clone())
                            else {
                                continue;
                            };
                            let rx = gx.rem_euclid(16);
                            let rz = gz.rem_euclid(16);
                            let found_y = {
                                let guard = chunk.read().await;
                                let mut y_hit = None;
                                for y in (min_y..=max_y).rev() {
                                    let at = |yy: i32| {
                                        guard.blocks.get_block(
                                            pumpkin_world::coordinates::ChunkRelativeBlockCoordinates::from(
                                                Vector3::new(rx, yy, rz),
                                            ),
                                        )
                                    };
                                    let Some(floor) = at(y) else {
                                        continue;
                                    };
                                    if !crate::block::spawner::is_spawnable_surface(floor) {
                                        continue;
                                    }
                                    if at(y + 1).is_some_and(golem_passable)
                                        && at(y + 2).is_some_and(golem_passable)
                                        && at(y + 3).is_some_and(golem_passable)
                                    {
                                        y_hit = Some(y + 1);
                                        break;
                                    }
                                }
                                y_hit
                            };
                            let Some(gy) = found_y else {
                                continue;
                            };
                            let spawn_pos = Vector3::new(
                                f64::from(gx) + 0.5,
                                f64::from(gy),
                                f64::from(gz) + 0.5,
                            );
                            if self
                                .spawn_checked_mob(
                                    EntityType::IRON_GOLEM,
                                    spawn_pos,
                                    crate::block::spawner::MobSource::Village(vp),
                                )
                                .await
                            {
                                break;
                            }
                        }
                        break;
                    }
                }
            }
        }
    }
}

#[derive(Serialize)]
pub(crate) struct VillagerData {
    biome: VarInt,
    profession: VarInt,
    level: VarInt,
}

impl World {
    pub(crate) async fn villager_origin(&self, entity: &crate::entity::Entity) -> VillagerBiome {
        if let Some(&origin) = entity.villager_origin.get() {
            return origin;
        }
        let origin = self.villager_biome_at(entity.block_pos.load()).await;
        *entity.villager_origin.get_or_init(|| origin)
    }
    pub(crate) async fn villager_appearance(&self, entity: &crate::entity::Entity) -> VillagerData {
        let (biome, profession, level) = {
            let manager = self.villager_trades.lock().await;
            let rec = manager.villagers.get(&entity.entity_uuid);
            let (profession, level) = if !pumpkin_config::advanced_config()
                .mob_ai
                .villager_professions_and_leveling
            {
                (Profession::Farmer.protocol_id(), 1)
            } else if let Some(rec) =
                rec.filter(|r| !r.unassigned && (r.biome.is_some() || r.boat.is_some() || r.xp > 0))
            {
                (
                    rec.profession.protocol_id(),
                    VillagerManager::level_for_xp(rec.xp),
                )
            } else {
                (0, 1)
            };
            (rec.and_then(|r| r.biome), profession, level)
        };
        let origin = match biome {
            Some(b) => b,
            None => self.villager_origin(entity).await,
        };
        VillagerData {
            biome: VarInt(origin.protocol_id()),
            profession: VarInt(profession),
            level: VarInt(i32::from(level)),
        }
    }

    pub(crate) async fn sync_villager_appearance(&self, entity: &crate::entity::Entity) {
        if entity.entity_type == EntityType::VILLAGER {
            entity
                .send_meta_data(&[Metadata::new(
                    18,
                    MetaDataType::VillagerData,
                    self.villager_appearance(entity).await,
                )])
                .await;
        }
    }
}
