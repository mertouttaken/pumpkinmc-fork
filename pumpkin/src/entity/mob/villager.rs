use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
};

use pumpkin_data::{entity::EntityType, item::Item};
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::item::ItemStack;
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

    /// Returns dynamic profession trades unlocked up to `level` (1..=5).
    pub fn trades(self, level: u8) -> Vec<(ItemStack, ItemStack)> {
        self.offers(level, Uuid::nil())
    }
    pub fn offers(self, level: u8, uuid: Uuid) -> Vec<(ItemStack, ItemStack)> {
        let mut out = Vec::with_capacity(8);
        match self {
            Self::Farmer => {
                out.push((
                    ItemStack::new(20, Item::WHEAT),
                    ItemStack::new(1, Item::EMERALD),
                ));
                out.push((
                    ItemStack::new(1, Item::EMERALD),
                    ItemStack::new(6, Item::BREAD),
                ));
                if level >= 2 {
                    out.push((
                        ItemStack::new(6, Item::PUMPKIN),
                        ItemStack::new(1, Item::EMERALD),
                    ));
                    out.push((
                        ItemStack::new(1, Item::EMERALD),
                        ItemStack::new(4, Item::APPLE),
                    ));
                }
                if level >= 3 {
                    out.push((
                        ItemStack::new(4, Item::MELON),
                        ItemStack::new(1, Item::EMERALD),
                    ));
                    out.push((
                        ItemStack::new(3, Item::EMERALD),
                        ItemStack::new(18, Item::COOKIE),
                    ));
                }
                if level >= 4 {
                    out.push((
                        ItemStack::new(3, Item::EMERALD),
                        ItemStack::new(3, Item::GOLDEN_CARROT),
                    ));
                }
                if level >= 5 {
                    out.push((
                        ItemStack::new(4, Item::EMERALD),
                        ItemStack::new(3, Item::GLISTERING_MELON_SLICE),
                    ));
                }
            }
            Self::Librarian => {
                out.push((
                    ItemStack::new(24, Item::PAPER),
                    ItemStack::new(1, Item::EMERALD),
                ));
                out.push((
                    ItemStack::new(9, Item::EMERALD),
                    ItemStack::new(1, Item::BOOKSHELF),
                ));
                out.push(crate::entity::enchanting::librarian_book(
                    uuid.as_u128() as u64
                ));
                if level >= 2 {
                    out.push((
                        ItemStack::new(4, Item::BOOK),
                        ItemStack::new(1, Item::EMERALD),
                    ));
                    out.push((
                        ItemStack::new(1, Item::EMERALD),
                        ItemStack::new(1, Item::LANTERN),
                    ));
                }
                if level >= 3 {
                    out.push((
                        ItemStack::new(5, Item::EMERALD),
                        ItemStack::new(1, Item::CLOCK),
                    ));
                    out.push((
                        ItemStack::new(4, Item::EMERALD),
                        ItemStack::new(1, Item::COMPASS),
                    ));
                }
                if level >= 4 {
                    out.push((
                        ItemStack::new(20, Item::EMERALD),
                        ItemStack::new(1, Item::NAME_TAG),
                    ));
                }
            }
            Self::Armorer => {
                out.push((
                    ItemStack::new(15, Item::COAL),
                    ItemStack::new(1, Item::EMERALD),
                ));
                out.push((
                    ItemStack::new(5, Item::EMERALD),
                    ItemStack::new(1, Item::IRON_HELMET),
                ));
                if level >= 2 {
                    out.push((
                        ItemStack::new(4, Item::IRON_INGOT),
                        ItemStack::new(1, Item::EMERALD),
                    ));
                    out.push((
                        ItemStack::new(9, Item::EMERALD),
                        ItemStack::new(1, Item::IRON_CHESTPLATE),
                    ));
                }
                if level >= 3 {
                    out.push((
                        ItemStack::new(1, Item::DIAMOND),
                        ItemStack::new(1, Item::EMERALD),
                    ));
                    out.push((
                        ItemStack::new(5, Item::EMERALD),
                        ItemStack::new(1, Item::SHIELD),
                    ));
                }
                if level >= 4 {
                    out.push((
                        ItemStack::new(14, Item::EMERALD),
                        ItemStack::new(1, Item::DIAMOND_LEGGINGS),
                    ));
                }
                if level >= 5 {
                    out.push((
                        ItemStack::new(16, Item::EMERALD),
                        ItemStack::new(1, Item::DIAMOND_CHESTPLATE),
                    ));
                }
            }
            Self::Weaponsmith => {
                out.push((
                    ItemStack::new(15, Item::COAL),
                    ItemStack::new(1, Item::EMERALD),
                ));
                out.push((
                    ItemStack::new(3, Item::EMERALD),
                    ItemStack::new(1, Item::IRON_AXE),
                ));
                if level >= 2 {
                    out.push((
                        ItemStack::new(4, Item::IRON_INGOT),
                        ItemStack::new(1, Item::EMERALD),
                    ));
                    out.push((
                        ItemStack::new(7, Item::EMERALD),
                        ItemStack::new(1, Item::IRON_SWORD),
                    ));
                }
                if level >= 3 {
                    out.push((
                        ItemStack::new(1, Item::DIAMOND),
                        ItemStack::new(1, Item::EMERALD),
                    ));
                    out.push((
                        ItemStack::new(12, Item::EMERALD),
                        ItemStack::new(1, Item::DIAMOND_AXE),
                    ));
                }
                if level >= 4 {
                    out.push((
                        ItemStack::new(15, Item::EMERALD),
                        ItemStack::new(1, Item::DIAMOND_SWORD),
                    ));
                }
            }
            Self::Toolsmith => {
                out.push((
                    ItemStack::new(15, Item::COAL),
                    ItemStack::new(1, Item::EMERALD),
                ));
                out.push((
                    ItemStack::new(1, Item::EMERALD),
                    ItemStack::new(1, Item::STONE_PICKAXE),
                ));
                if level >= 2 {
                    out.push((
                        ItemStack::new(4, Item::IRON_INGOT),
                        ItemStack::new(1, Item::EMERALD),
                    ));
                    out.push((
                        ItemStack::new(4, Item::EMERALD),
                        ItemStack::new(1, Item::IRON_PICKAXE),
                    ));
                }
                if level >= 3 {
                    out.push((
                        ItemStack::new(1, Item::DIAMOND),
                        ItemStack::new(1, Item::EMERALD),
                    ));
                    out.push((
                        ItemStack::new(12, Item::EMERALD),
                        ItemStack::new(1, Item::DIAMOND_PICKAXE),
                    ));
                }
            }
            Self::Cleric => {
                out.push((
                    ItemStack::new(32, Item::ROTTEN_FLESH),
                    ItemStack::new(1, Item::EMERALD),
                ));
                out.push((
                    ItemStack::new(1, Item::EMERALD),
                    ItemStack::new(2, Item::REDSTONE),
                ));
                if level >= 2 {
                    out.push((
                        ItemStack::new(3, Item::GOLD_INGOT),
                        ItemStack::new(1, Item::EMERALD),
                    ));
                    out.push((
                        ItemStack::new(1, Item::EMERALD),
                        ItemStack::new(1, Item::LAPIS_LAZULI),
                    ));
                }
                if level >= 3 {
                    out.push((
                        ItemStack::new(4, Item::EMERALD),
                        ItemStack::new(1, Item::GLOWSTONE),
                    ));
                    out.push((
                        ItemStack::new(5, Item::EMERALD),
                        ItemStack::new(1, Item::ENDER_PEARL),
                    ));
                }
                if level >= 4 {
                    out.push((
                        ItemStack::new(3, Item::EMERALD),
                        ItemStack::new(1, Item::EXPERIENCE_BOTTLE),
                    ));
                }
            }
            Self::Butcher => {
                out.push((
                    ItemStack::new(14, Item::CHICKEN),
                    ItemStack::new(1, Item::EMERALD),
                ));
                out.push((
                    ItemStack::new(1, Item::EMERALD),
                    ItemStack::new(5, Item::COOKED_PORKCHOP),
                ));
                if level >= 2 {
                    out.push((
                        ItemStack::new(15, Item::COAL),
                        ItemStack::new(1, Item::EMERALD),
                    ));
                    out.push((
                        ItemStack::new(1, Item::EMERALD),
                        ItemStack::new(8, Item::COOKED_CHICKEN),
                    ));
                }
                if level >= 3 {
                    out.push((
                        ItemStack::new(10, Item::BEEF),
                        ItemStack::new(1, Item::EMERALD),
                    ));
                }
            }
            Self::Shepherd => {
                out.push((
                    ItemStack::new(18, Item::WHITE_WOOL),
                    ItemStack::new(1, Item::EMERALD),
                ));
                out.push((
                    ItemStack::new(2, Item::EMERALD),
                    ItemStack::new(1, Item::SHEARS),
                ));
                if level >= 2 {
                    out.push((
                        ItemStack::new(1, Item::EMERALD),
                        ItemStack::new(1, Item::WHITE_WOOL),
                    ));
                    out.push((
                        ItemStack::new(3, Item::EMERALD),
                        ItemStack::new(1, Item::WHITE_BED),
                    ));
                }
                if level >= 3 {
                    out.push((
                        ItemStack::new(2, Item::EMERALD),
                        ItemStack::new(3, Item::PAINTING),
                    ));
                }
            }
            Self::Fletcher => {
                out.push((
                    ItemStack::new(32, Item::STICK),
                    ItemStack::new(1, Item::EMERALD),
                ));
                out.push((
                    ItemStack::new(1, Item::EMERALD),
                    ItemStack::new(16, Item::ARROW),
                ));
                if level >= 2 {
                    out.push((
                        ItemStack::new(26, Item::FLINT),
                        ItemStack::new(1, Item::EMERALD),
                    ));
                    out.push((
                        ItemStack::new(2, Item::EMERALD),
                        ItemStack::new(1, Item::BOW),
                    ));
                }
                if level >= 3 {
                    out.push((
                        ItemStack::new(14, Item::STRING),
                        ItemStack::new(1, Item::EMERALD),
                    ));
                    out.push((
                        ItemStack::new(3, Item::EMERALD),
                        ItemStack::new(1, Item::CROSSBOW),
                    ));
                }
            }
            Self::Cartographer => {
                out.push((
                    ItemStack::new(24, Item::PAPER),
                    ItemStack::new(1, Item::EMERALD),
                ));
                out.push((
                    ItemStack::new(7, Item::EMERALD),
                    ItemStack::new(1, Item::MAP),
                ));
                if level >= 2 {
                    out.push((
                        ItemStack::new(11, Item::GLASS_PANE),
                        ItemStack::new(1, Item::EMERALD),
                    ));
                    out.push((
                        ItemStack::new(7, Item::EMERALD),
                        ItemStack::new(1, Item::ITEM_FRAME),
                    ));
                }
            }
            Self::Mason => {
                out.push((
                    ItemStack::new(10, Item::CLAY_BALL),
                    ItemStack::new(1, Item::EMERALD),
                ));
                out.push((
                    ItemStack::new(1, Item::EMERALD),
                    ItemStack::new(10, Item::BRICK),
                ));
                if level >= 2 {
                    out.push((
                        ItemStack::new(20, Item::STONE),
                        ItemStack::new(1, Item::EMERALD),
                    ));
                    out.push((
                        ItemStack::new(1, Item::EMERALD),
                        ItemStack::new(4, Item::CHISELED_STONE_BRICKS),
                    ));
                }
                if level >= 3 {
                    out.push((
                        ItemStack::new(12, Item::QUARTZ),
                        ItemStack::new(1, Item::EMERALD),
                    ));
                    out.push((
                        ItemStack::new(1, Item::EMERALD),
                        ItemStack::new(1, Item::QUARTZ_BLOCK),
                    ));
                }
            }
            Self::Fisherman => {
                out.push((
                    ItemStack::new(20, Item::STRING),
                    ItemStack::new(1, Item::EMERALD),
                ));
                out.push((
                    ItemStack::new(3, Item::EMERALD),
                    ItemStack::new(1, Item::COD_BUCKET),
                ));
                if level >= 2 {
                    out.push((
                        ItemStack::new(15, Item::COD),
                        ItemStack::new(1, Item::EMERALD),
                    ));
                    out.push((
                        ItemStack::new(2, Item::EMERALD),
                        ItemStack::new(1, Item::CAMPFIRE),
                    ));
                }
                if level >= 3 {
                    out.push((
                        ItemStack::new(13, Item::SALMON),
                        ItemStack::new(1, Item::EMERALD),
                    ));
                    out.push((
                        ItemStack::new(7, Item::EMERALD),
                        ItemStack::new(1, Item::FISHING_ROD),
                    ));
                }
            }
            Self::Leatherworker => {
                out.push((
                    ItemStack::new(6, Item::LEATHER),
                    ItemStack::new(1, Item::EMERALD),
                ));
                out.push((
                    ItemStack::new(3, Item::EMERALD),
                    ItemStack::new(1, Item::LEATHER_LEGGINGS),
                ));
                if level >= 2 {
                    out.push((
                        ItemStack::new(7, Item::EMERALD),
                        ItemStack::new(1, Item::LEATHER_CHESTPLATE),
                    ));
                }
                if level >= 3 {
                    out.push((
                        ItemStack::new(6, Item::EMERALD),
                        ItemStack::new(1, Item::SADDLE),
                    ));
                }
            }
        }
        out
    }
}

/// Scans within 6 blocks of a villager to detect its claimed workstation profession.
pub async fn detect_villager_profession(world: &World, entity_id: i32) -> Profession {
    let pos = {
        let entities = world.entities.read().await;
        entities
            .values()
            .find(|e| e.get_entity().entity_id == entity_id)
            .map(|e| e.get_entity().block_pos.load())
    };
    if let Some(center) = pos {
        for dy in -1..=2 {
            for dx in -5..=5 {
                for dz in -5..=5 {
                    let check = center.offset(Vector3::new(dx, dy, dz));
                    if let Ok(block) = world.get_block(&check).await
                        && let Some(prof) = Profession::from_workstation(block.name)
                    {
                        return prof;
                    }
                }
            }
        }
    }
    Profession::from_entity_id(entity_id)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VillagerRecord {
    pub profession: Profession,
    pub xp: u32,
    pub uses: Vec<i32>,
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
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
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

    pub fn get_or_init_villager(
        &mut self,
        uuid: Uuid,
        detected_profession: Profession,
    ) -> (Profession, u8, u32, Vec<i32>) {
        let rec = self.villagers.entry(uuid).or_insert_with(|| {
            let count = detected_profession.trades(1).len();
            VillagerRecord {
                profession: detected_profession,
                xp: 0,
                uses: vec![0; count],
            }
        });
        if rec.xp == 0 && rec.profession != detected_profession {
            rec.profession = detected_profession;
            rec.uses = vec![0; detected_profession.trades(1).len()];
        }
        let level = Self::level_for_xp(rec.xp);
        let needed = rec.profession.trades(level).len();
        if rec.uses.len() < needed {
            rec.uses.resize(needed, 0);
        }
        (rec.profession, level, rec.xp, rec.uses.clone())
    }

    pub fn record_trade(
        &mut self,
        uuid: Uuid,
        trade: Option<(usize, &ItemStack, &ItemStack)>,
        xp_gain: u32,
    ) -> Option<(Profession, u8, u32, Vec<i32>)> {
        let rec = self.villagers.get_mut(&uuid)?;
        if let Some((index, cost, result)) = trade {
            // Open menus are snapshots. Revalidate the shared offer before taking payment.
            let offers = rec.profession.offers(Self::level_for_xp(rec.xp), uuid);
            let (price, reward) = offers.get(index)?;
            let used = rec.uses.get_mut(index)?;
            if *used
                >= pumpkin_config::advanced_config()
                    .mob_ai
                    .villager_trade_limit
                || cost != price
                || cost.item_count != price.item_count
                || result != reward
                || result.item_count != reward.item_count
            {
                return None;
            }
            *used = used.saturating_add(1);
        }
        rec.xp = rec.xp.saturating_add(xp_gain);
        let level = Self::level_for_xp(rec.xp);
        let needed = rec.profession.trades(level).len();
        if rec.uses.len() < needed {
            rec.uses.resize(needed, 0);
        }
        let out = (rec.profession, level, rec.xp, rec.uses.clone());
        let world_path = pumpkin_config::BASIC_CONFIG.get_world_path();
        if let Err(err) = self.save(&world_path) {
            log::error!("Failed to save villager state: {err}");
        }
        Some(out)
    }

    /// Vanilla twice-daily restock cycle (morning ~2000 ticks and afternoon ~9000 ticks).
    pub fn maybe_restock(&mut self, day_time: i64) {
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
        self.last_restock_window = slot;
        let mut changed = false;
        for rec in self.villagers.values_mut() {
            for u in &mut rec.uses {
                if *u != 0 {
                    *u = 0;
                    changed = true;
                }
            }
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
        let spawn_enabled = self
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
                        let gy = self
                            .get_top_block(pumpkin_util::math::vector2::Vector2::new(gx, gz))
                            .await
                            + 1;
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
