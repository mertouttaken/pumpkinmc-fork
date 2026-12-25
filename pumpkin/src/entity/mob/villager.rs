use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
};

use super::trades::Trade;
use pumpkin_data::entity::EntityType;
use pumpkin_util::math::vector3::Vector3;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const VILLAGERS_FILE: &str = "pumpkin-villagers-v1.json";

use crate::{entity::player::Player, world::World};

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

/// Scans within 6 blocks of a villager to detect its claimed workstation profession.
pub async fn detect_villager_profession(world: &World, entity_id: i32) -> Profession {
    let target = {
        let entities = world.entities.read().await;
        entities
            .values()
            .find(|e| e.get_entity().entity_id == entity_id)
            .map(|e| {
                (
                    e.get_entity().block_pos.load(),
                    e.get_entity().entity_uuid.as_u128() as i32,
                )
            })
    };
    if let Some((center, seed)) = target {
        for dy in -1..=2 {
            for dx in -5..=5 {
                for dz in -5..=5 {
                    let check = center.offset(Vector3::new(dx, dy, dz));
                    if let Some(block) = crate::entity::ai::path::loaded_state(world, check)
                        .await
                        .and_then(pumpkin_data::block::Block::from_state_id)
                        && let Some(prof) = Profession::from_workstation(block.name)
                    {
                        return prof;
                    }
                }
            }
        }
        return Profession::from_entity_id(seed);
    }
    Profession::from_entity_id(entity_id)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VillagerRecord {
    pub profession: Profession,
    pub xp: u32,
    pub uses: Vec<i32>,
    #[serde(default)]
    pub demand: Vec<i32>,
    #[serde(default)]
    pub restock_window: Option<i64>,
}

#[derive(Default)]
pub struct VillagerManager {
    load_failed: bool,
    pub villagers: HashMap<Uuid, VillagerRecord>,
    pub last_restock_window: i64,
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
                    last_restock_window: -1,
                    ..Self::default()
                });
            }
            Err(err) => return Err(err),
        };
        let villagers: HashMap<Uuid, VillagerRecord> = serde_json::from_str(&raw)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        Ok(Self {
            villagers,
            last_restock_window: -1,
            load_failed: false,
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

    fn snapshot(rec: &mut VillagerRecord, uuid: Uuid) -> (Vec<Trade>, u8, u32, Vec<i32>) {
        let level = Self::level_for_xp(rec.xp);
        let n = rec.profession.offer_count(level);
        rec.uses.resize(n, 0);
        rec.demand.resize(n, 0);
        let zero = vec![0; n];
        let demand = if pumpkin_config::advanced_config()
            .gameplay
            .villager_demand_pricing
        {
            &rec.demand
        } else {
            &zero
        };
        (
            rec.profession.offers(level, uuid, demand),
            level,
            rec.xp,
            rec.uses.clone(),
        )
    }

    pub(crate) fn get_or_init_villager(
        &mut self,
        uuid: Uuid,
        detected_profession: Profession,
    ) -> (Vec<Trade>, u8, u32, Vec<i32>) {
        let window = self.last_restock_window;
        let rec = self
            .villagers
            .entry(uuid)
            .or_insert_with(|| VillagerRecord {
                profession: detected_profession,
                xp: 0,
                uses: vec![],
                demand: vec![],
                restock_window: Some(window),
            });
        if rec.xp == 0 && rec.profession != detected_profession {
            rec.profession = detected_profession;
            rec.uses.clear();
            rec.demand.clear();
        }
        Self::snapshot(rec, uuid)
    }

    pub(crate) fn record_trade(
        &mut self,
        uuid: Uuid,
        trade: Option<(usize, &Trade)>,
        xp_gain: u32,
    ) -> Option<(Vec<Trade>, u8, u32, Vec<i32>)> {
        let rec = self.villagers.get_mut(&uuid)?;
        let before = rec.clone();
        let gain = if let Some((index, snapshot)) = trade {
            // A different viewer may have consumed the last use or changed the price.
            let level = Self::level_for_xp(rec.xp);
            let n = rec.profession.offer_count(level);
            let zero = vec![0; n];
            let demand = if pumpkin_config::advanced_config()
                .gameplay
                .villager_demand_pricing
            {
                &rec.demand
            } else {
                &zero
            };
            let offers = rec.profession.offers(level, uuid, demand);
            let actual = offers.get(index)?;
            let used = rec.uses.get_mut(index)?;
            if *used >= actual.limit || !actual.same_as(snapshot) {
                return None;
            }
            *used += 1;
            actual.xp
        } else {
            xp_gain
        };
        rec.xp = rec.xp.saturating_add(gain);
        let out = Self::snapshot(rec, uuid);
        if let Err(err) = self.save(&pumpkin_config::BASIC_CONFIG.get_world_path()) {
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
        let day = day_time.div_euclid(24_000);
        let time_of_day = day_time.rem_euclid(24_000);
        let slot = if time_of_day >= 9_000 {
            day * 2 + 1
        } else if time_of_day >= 2_000 {
            day * 2
        } else {
            return;
        };
        if slot == self.last_restock_window {
            return;
        }
        self.last_restock_window = slot;
        let mut changed = false;
        for (&uuid, rec) in &mut self.villagers {
            if rec.restock_window == Some(slot) {
                continue;
            }
            rec.restock_window = Some(slot);
            if rec.uses.iter().all(|&u| u == 0) && rec.demand.iter().all(|&d| d <= 0) {
                continue;
            }
            let (offers, _, _, _) = Self::snapshot(rec, uuid);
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
            changed = true;
        }
        if changed {
            let world_path = pumpkin_config::BASIC_CONFIG.get_world_path();
            if let Err(err) = self.save(&world_path) {
                log::error!("Failed to save restocked villagers: {err}");
            }
        }
    }
}

impl World {
    /// Restock trades and check clustered villagers for natural golem spawning.
    pub async fn tick_villages(self: &std::sync::Arc<Self>, players: &[std::sync::Arc<Player>]) {
        let day_time = self.level_time.lock().await.time_of_day;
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
        if spawn_enabled && !players.is_empty() && rand::random::<u8>() % 15 == 0 {
            let (villager_positions, golem_positions): (Vec<Vector3<f64>>, Vec<Vector3<f64>>) = {
                let entities = self.entities.read().await;
                let mut v = Vec::new();
                let mut g = Vec::new();
                for ent in entities.values() {
                    let e = ent.get_entity();
                    if !ent
                        .get_living_entity()
                        .is_some_and(|l| l.health.load() > 0.0)
                    {
                        continue;
                    }
                    if e.entity_type == EntityType::VILLAGER {
                        v.push(e.pos.load());
                    } else if e.entity_type == EntityType::IRON_GOLEM {
                        g.push(e.pos.load());
                    }
                }
                (v, g)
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
                    if cluster >= 3 && !has_golem {
                        let gx = vp.x.floor() as i32;
                        let gz = vp.z.floor() as i32;
                        let chunk = pumpkin_util::math::vector2::Vector2::new(
                            gx.div_euclid(16),
                            gz.div_euclid(16),
                        );
                        if !self.level.is_chunk_watched(&chunk) {
                            continue;
                        }
                        let Some(top) = self
                            .loaded_top_block(pumpkin_util::math::vector2::Vector2::new(gx, gz))
                            .await
                        else {
                            continue;
                        };
                        let gy = top + 1;
                        let spawn_pos =
                            Vector3::new(f64::from(gx) + 0.5, f64::from(gy), f64::from(gz) + 0.5);
                        let golem =
                            crate::entity::mob::from_type(EntityType::IRON_GOLEM, spawn_pos, self)
                                .await;
                        self.spawn_entity(golem).await;
                        break;
                    }
                }
            }
        }
    }
}
