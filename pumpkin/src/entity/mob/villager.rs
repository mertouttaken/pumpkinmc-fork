use std::collections::HashMap;

use pumpkin_data::{
    entity::{EffectType, EntityType},
    item::Item,
    sound::{Sound, SoundCategory},
};
use pumpkin_util::{math::vector3::Vector3, text::TextComponent};
use pumpkin_world::item::ItemStack;
use uuid::Uuid;

use crate::{
    entity::player::Player,
    world::{
        World,
        bossbar::{Bossbar, BossbarColor, BossbarDivisions},
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

#[derive(Default)]
pub struct RaidManager {
    pub active: Option<ActiveRaid>,
    pub villager_xp: HashMap<i32, u32>,
}

pub struct ActiveRaid {
    pub bossbar_id: Uuid,
    pub center: Vector3<f64>,
    pub wave: u8,
    pub max_waves: u8,
    pub raiders: Vec<Uuid>,
    pub initial_count: usize,
    pub shown_to: Vec<Uuid>,
}

impl RaidManager {
    pub fn villager_level(&self, entity_id: i32) -> (u8, u32) {
        let xp = self.villager_xp.get(&entity_id).copied().unwrap_or(0);
        let level = match xp {
            0..=9 => 1,
            10..=69 => 2,
            70..=149 => 3,
            150..=249 => 4,
            _ => 5,
        };
        (level, xp)
    }

    pub fn add_villager_xp(&mut self, entity_id: i32, amount: u32) {
        *self.villager_xp.entry(entity_id).or_insert(0) += amount;
    }
}

async fn spawn_raid_wave(
    world: &std::sync::Arc<World>,
    center: Vector3<f64>,
    wave: u8,
) -> Vec<Uuid> {
    let mut specs: Vec<EntityType> = Vec::new();
    match wave {
        1 => {
            specs.extend([EntityType::PILLAGER; 4]);
        }
        2 => {
            specs.extend([EntityType::PILLAGER; 3]);
            specs.extend([EntityType::VINDICATOR; 2]);
        }
        _ => {
            specs.extend([EntityType::PILLAGER; 3]);
            specs.extend([EntityType::VINDICATOR; 2]);
            specs.push(EntityType::RAVAGER);
        }
    }
    let mut ids = Vec::with_capacity(specs.len());
    for (i, kind) in specs.into_iter().enumerate() {
        let angle = (i as f64) * 1.1 + rand::random::<f64>();
        let dist = 18.0 + rand::random::<f64>() * 8.0;
        let x = (center.x + angle.cos() * dist).floor() as i32;
        let z = (center.z + angle.sin() * dist).floor() as i32;
        let y = world
            .get_top_block(pumpkin_util::math::vector2::Vector2::new(x, z))
            .await
            + 1;
        let spawn_pos = Vector3::new(f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5);
        let mob = crate::entity::mob::from_type(kind, spawn_pos, world).await;
        ids.push(mob.get_entity().entity_uuid);
        world.spawn_entity(mob).await;
    }
    ids
}

impl World {
    /// Checks for Bad Omen raid triggers near villagers and progresses active raid waves.
    /// Called every 40 ticks (2 seconds) from `World::tick` for minimal CPU overhead.
    pub async fn tick_raids(self: &std::sync::Arc<Self>, players: &[std::sync::Arc<Player>]) {
        if !pumpkin_config::advanced_config().mob_ai.raids_enabled || players.is_empty() {
            return;
        }
        let has_active = self.raids.lock().await.active.is_some();
        if !has_active {
            // Check if any player with Bad Omen / Raid Omen is near a villager.
            for player in players {
                let has_omen = player
                    .living_entity
                    .get_effect(EffectType::BadOmen)
                    .await
                    .is_some()
                    || player
                        .living_entity
                        .get_effect(EffectType::RaidOmen)
                        .await
                        .is_some();
                if !has_omen {
                    continue;
                }
                let p_pos = player.position();
                let near_villager = {
                    let entities = self.entities.read().await;
                    entities.values().any(|e| {
                        e.get_entity().entity_type == EntityType::VILLAGER
                            && e.get_entity().pos.load().squared_distance_to_vec(p_pos) < 576.0
                    })
                };
                if near_villager {
                    {
                        let mut effects = player.living_entity.active_effects.lock().await;
                        effects.remove(&EffectType::BadOmen);
                        effects.remove(&EffectType::RaidOmen);
                    }
                    let raiders = spawn_raid_wave(self, p_pos, 1).await;
                    let count = raiders.len().max(1);
                    let bossbar_id = Uuid::new_v4();
                    let max_waves = pumpkin_config::advanced_config().mob_ai.raid_waves;
                    let bar = Bossbar {
                        uuid: bossbar_id,
                        title: TextComponent::text(format!("Raid - Wave 1/{max_waves}")),
                        health: 1.0,
                        color: BossbarColor::Red,
                        division: BossbarDivisions::Notches10,
                        flags: crate::world::bossbar::BossbarFlags::NoFlags,
                    };
                    let mut shown_to = Vec::new();
                    for pl in players {
                        if pl.position().squared_distance_to_vec(p_pos) < 4096.0 {
                            pl.send_bossbar(&bar).await;
                            shown_to.push(pl.gameprofile.id);
                        }
                    }
                    self.play_sound(Sound::EventRaidHorn, SoundCategory::Hostile, &p_pos)
                        .await;
                    self.raids.lock().await.active = Some(ActiveRaid {
                        bossbar_id,
                        center: p_pos,
                        wave: 1,
                        max_waves,
                        raiders,
                        initial_count: count,
                        shown_to,
                    });
                    return;
                }
            }
            return;
        }

        // Progress active raid
        let mut advance_to: Option<(Vector3<f64>, u8, Uuid, Vec<Uuid>)> = None;
        let mut victory: Option<(Vector3<f64>, Uuid, Vec<Uuid>)> = None;
        let mut update_bar: Option<(Uuid, f32, Vec<Uuid>)> = None;

        {
            let entities = self.entities.read().await;
            let mut mgr = self.raids.lock().await;
            if let Some(raid) = mgr.active.as_mut() {
                raid.raiders.retain(|id| {
                    entities
                        .get(id)
                        .and_then(|e| e.get_living_entity())
                        .is_some_and(|l| l.health.load() > 0.0)
                });
                if raid.raiders.is_empty() {
                    if raid.wave >= raid.max_waves {
                        victory = Some((raid.center, raid.bossbar_id, raid.shown_to.clone()));
                        mgr.active = None;
                    } else {
                        raid.wave += 1;
                        advance_to = Some((
                            raid.center,
                            raid.wave,
                            raid.bossbar_id,
                            raid.shown_to.clone(),
                        ));
                    }
                } else {
                    let frac = (raid.raiders.len() as f32 / raid.initial_count.max(1) as f32)
                        .clamp(0.0, 1.0);
                    update_bar = Some((raid.bossbar_id, frac, raid.shown_to.clone()));
                }
            }
        }

        if let Some((bar_id, frac, shown)) = update_bar {
            for pl in players {
                if shown.contains(&pl.gameprofile.id) {
                    pl.update_bossbar_health(&bar_id, frac).await;
                }
            }
        } else if let Some((center, next_wave, bar_id, shown)) = advance_to {
            let new_raiders = spawn_raid_wave(self, center, next_wave).await;
            let count = new_raiders.len().max(1);
            if let Some(raid) = self.raids.lock().await.active.as_mut() {
                raid.raiders = new_raiders;
                raid.initial_count = count;
            }
            let max_waves = pumpkin_config::advanced_config().mob_ai.raid_waves;
            let title = TextComponent::text(format!("Raid - Wave {next_wave}/{max_waves}"));
            for pl in players {
                if shown.contains(&pl.gameprofile.id) {
                    pl.update_bossbar_title(&bar_id, title.clone()).await;
                    pl.update_bossbar_health(&bar_id, 1.0).await;
                }
            }
            self.play_sound(Sound::EventRaidHorn, SoundCategory::Hostile, &center)
                .await;
        } else if let Some((center, bar_id, shown)) = victory {
            for pl in players {
                if shown.contains(&pl.gameprofile.id) {
                    pl.remove_bossbar(bar_id).await;
                }
                if pl.position().squared_distance_to_vec(center) < 4096.0 {
                    pl.receive_effect(EffectType::HeroOfTheVillage, 48_000, 0, 1.0)
                        .await;
                }
            }
        }
    }
}
