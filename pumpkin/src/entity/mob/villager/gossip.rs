use super::{Profession, VillagerManager, VillagerRecord, World};
use crate::entity::{ai::goal::target_goal::visible, living::LivingEntity};
use pumpkin_data::entity::EntityType;
use pumpkin_util::math::{position::BlockPos, vector3::Vector3};
use rand::seq::{IteratorRandom, SliceRandom};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub(super) struct Gossip {
    pub(super) positive: u8,
    hurt: u8,
    killed: u8,
}
impl Gossip {
    pub(super) fn score(self) -> i16 {
        i16::from(self.positive.min(25))
            - i16::from(self.hurt.min(200))
            - 5 * i16::from(self.killed.min(100))
    }
    fn fade(&mut self) -> bool {
        self.positive = self.positive.saturating_sub(1);
        self.hurt = self.hurt.saturating_sub(20);
        self.killed = self.killed.saturating_sub(10);
        for value in [&mut self.positive, &mut self.hurt, &mut self.killed] {
            if *value < 2 {
                *value = 0;
            }
        }
        *self != Self::default()
    }
}

#[derive(Clone, Copy)]
enum News {
    Cure,
    Hit,
    Kill,
    Trade,
}
type Report = (Uuid, News, u8);

impl VillagerRecord {
    // Permanent cure credit stays with the original villager.
    fn reports(&self) -> Vec<Report> {
        let personal = self.gossip.iter().flat_map(|(&id, g)| {
            [
                (id, News::Cure, g.positive.saturating_sub(5)),
                (id, News::Hit, g.hurt.saturating_sub(20)),
                (id, News::Kill, g.killed.saturating_sub(10)),
            ]
        });
        let trading = self
            .trading
            .iter()
            .map(|(&id, v)| (id, News::Trade, v.saturating_sub(20)));
        personal
            .chain(trading)
            .filter(|r| r.2 >= 2)
            .choose_multiple(&mut rand::thread_rng(), 10)
    }
    fn hear(&mut self, (player, kind, value): Report) -> bool {
        let slot = match kind {
            News::Cure => &mut self.gossip.entry(player).or_default().positive,
            News::Hit => &mut self.gossip.entry(player).or_default().hurt,
            News::Kill => &mut self.gossip.entry(player).or_default().killed,
            News::Trade => self.trading.entry(player).or_default(),
        };
        let changed = *slot < value;
        *slot = (*slot).max(value);
        changed
    }
}

impl VillagerManager {
    fn social_record(&mut self, id: Uuid) -> &mut VillagerRecord {
        let fresh = self.fresh(Profession::Farmer);
        self.villagers.entry(id).or_insert(fresh)
    }
    fn share(&mut self, a: Uuid, b: Uuid) {
        let from_a = self
            .villagers
            .get(&a)
            .map(VillagerRecord::reports)
            .unwrap_or_default();
        let from_b = self
            .villagers
            .get(&b)
            .map(VillagerRecord::reports)
            .unwrap_or_default();
        for (id, news) in [(a, from_b), (b, from_a)] {
            for report in news {
                if self.social_record(id).hear(report) {
                    self.gossip_dirty = true;
                }
            }
        }
    }
    pub(crate) fn flush_gossip(&mut self) -> std::io::Result<()> {
        if self.gossip_dirty {
            self.save(&pumpkin_config::BASIC_CONFIG.get_world_path())?;
            self.gossip_dirty = false;
        }
        Ok(())
    }
    fn age_gossip(&mut self) {
        for rec in self.villagers.values_mut() {
            if !rec.gossip.is_empty() {
                rec.gossip.retain(|_, g| g.fade());
                self.gossip_dirty = true;
            }
        }
    }
}

impl LivingEntity {
    pub(crate) async fn villager_hurt_by(&self, player: Uuid) {
        if self.entity.entity_type != EntityType::VILLAGER {
            return;
        }
        let world = self.entity.world.read().await.clone();
        let id = self.entity.entity_uuid;
        let killed = self.health.load() <= 0.;
        let mut recipients = vec![];
        if killed {
            let origin = self.entity.pos.load().add_raw(0., 1.5, 0.);
            for (other, pos) in world.social_villagers().await {
                let d = pos.sub(&origin);
                if other != id
                    && d.x.abs() <= 16.
                    && d.z.abs() <= 16.
                    && d.y.abs() <= 10.
                    && visible(&world, origin, pos).await
                {
                    recipients.push(other);
                }
            }
        } else {
            recipients.push(id);
        }
        let mut state = world.villager_trades.lock().await;
        if !state.available() {
            return;
        }
        for target in recipients {
            let g = state
                .social_record(target)
                .gossip
                .entry(player)
                .or_default();
            if killed {
                g.killed = g.killed.saturating_add(25).min(100);
            } else {
                g.hurt = g.hurt.saturating_add(25).min(200);
            }
            state.gossip_dirty = true;
        }
    }
}

impl World {
    async fn social_villagers(&self) -> Vec<(Uuid, Vector3<f64>)> {
        self.entities
            .read()
            .await
            .values()
            .filter_map(|mob| {
                let e = mob.get_entity();
                (e.entity_type == EntityType::VILLAGER
                    && mob.get_living_entity()?.health.load() > 0.)
                    .then(|| (e.entity_uuid, e.pos.load().add_raw(0., 1.5, 0.)))
            })
            .collect()
    }

    pub(super) async fn tick_reputation(&self, age: i64) {
        let mut pairs = Vec::new();
        if age % 1200 == 0 {
            let mut villagers = self.social_villagers().await;
            villagers.shuffle(&mut rand::thread_rng());
            // One waiting candidate per cell bounds work even in dense trading halls.
            let mut waiting: HashMap<[i32; 3], (Uuid, Vector3<f64>)> = HashMap::new();
            for (id, pos) in villagers {
                let [x, y, z] = [pos.x, pos.y, pos.z].map(|p| (p / 2.).floor() as i32);
                let mut partner = None;
                'cells: for dx in [0, -1, 1] {
                    for dy in [0, -1, 1] {
                        for dz in [0, -1, 1] {
                            let key = [x + dx, y + dy, z + dz];
                            if let Some(&(_, p)) = waiting.get(&key)
                                && pos.squared_distance_to_vec(p) <= 4.
                            {
                                partner = waiting.remove(&key);
                                break 'cells;
                            }
                        }
                    }
                }
                if let Some((other, p)) = partner {
                    if visible(self, pos, p).await {
                        pairs.push((id, other));
                    }
                } else {
                    waiting.insert([x, y, z], (id, pos));
                }
            }
        }
        let mut state = self.villager_trades.lock().await;
        if !state.available() {
            return;
        }
        if age > 0 && age % 24000 == 0 {
            state.age_gossip();
        }
        for (a, b) in pairs {
            state.share(a, b);
        }
        if let Err(err) = state.flush_gossip() {
            log::error!("Failed to save villager reputation: {err}");
        }
    }

    pub(crate) async fn villager_boat(&self, pos: BlockPos) -> &'static str {
        let (chunk, _) = pos.chunk_and_chunk_relative_position();
        let section = (pos.0.y.div_euclid(16) + 4) as usize;
        let admin = self.admin.read().await;
        let name = admin
            .chunk_biomes
            .get(&chunk)
            .and_then(|ids| ids.get(section))
            .and_then(|id| pumpkin_registry::SYNCED_REGISTRIES.biome_name(*id))
            .unwrap_or("plains");
        match name.trim_start_matches("minecraft:") {
            "snowy_plains"
            | "ice_spikes"
            | "snowy_taiga"
            | "taiga"
            | "old_growth_pine_taiga"
            | "old_growth_spruce_taiga"
            | "snowy_beach"
            | "grove"
            | "snowy_slopes"
            | "frozen_peaks"
            | "jagged_peaks"
            | "frozen_river"
            | "frozen_ocean"
            | "deep_frozen_ocean" => "spruce_boat",
            "desert" | "badlands" | "wooded_badlands" | "eroded_badlands" | "jungle"
            | "sparse_jungle" | "bamboo_jungle" => "jungle_boat",
            "savanna" | "savanna_plateau" | "windswept_savanna" => "acacia_boat",
            "swamp" | "mangrove_swamp" => "dark_oak_boat",
            _ => "oak_boat",
        }
    }
}
