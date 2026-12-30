use super::{Profession, VillagerManager, VillagerRecord, World};
use crate::entity::{ai::goal::target_goal::visible, living::LivingEntity};
use pumpkin_data::entity::EntityType;
use pumpkin_util::math::{position::BlockPos, vector3::Vector3};
use rand::seq::{IteratorRandom, SliceRandom};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(super) struct Gossip {
    #[serde(alias = "minor_positive")]
    pub(super) positive: u8,
    #[serde(alias = "minor_negative")]
    hurt: u8,
    #[serde(alias = "major_negative")]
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
    pub(crate) fn forget_villager(&mut self, id: Uuid) {
        if self.villagers.remove(&id).is_some() {
            self.gossip_dirty = true;
        }
    }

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

type Villager = std::sync::Arc<dyn crate::entity::EntityBase>;
fn alive(mob: &Villager) -> bool {
    mob.get_living_entity()
        .is_some_and(|living| living.health.load() > 0.)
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
                if other.get_entity().entity_uuid != id
                    && d.x.abs() <= 16.
                    && d.z.abs() <= 16.
                    && d.y.abs() <= 10.
                    && visible(&world, origin, pos).await
                {
                    recipients.push(other);
                }
            }
        }
        let mut state = world.villager_trades.lock().await;
        if !state.available() {
            return;
        }
        if !killed && self.health.load() > 0. {
            let g = state.social_record(id).gossip.entry(player).or_default();
            let next = g.hurt.saturating_add(25).min(200);
            if next != g.hurt {
                g.hurt = next;
                state.gossip_dirty = true;
            }
        }
        for target in recipients.iter().filter(|v| alive(v)) {
            let g = state
                .social_record(target.get_entity().entity_uuid)
                .gossip
                .entry(player)
                .or_default();
            let next = g.killed.saturating_add(25).min(100);
            if next != g.killed {
                g.killed = next;
                state.gossip_dirty = true;
            }
        }
    }
}

impl World {
    async fn social_villagers(&self) -> Vec<(Villager, Vector3<f64>)> {
        self.entities
            .read()
            .await
            .values()
            .filter_map(|mob| {
                let e = mob.get_entity();
                (e.entity_type == EntityType::VILLAGER
                    && mob.get_living_entity()?.health.load() > 0.)
                    .then(|| (mob.clone(), e.pos.load().add_raw(0., 1.5, 0.)))
            })
            .collect()
    }

    pub(super) async fn tick_reputation(&self, age: i64) {
        let mut pairs = Vec::new();
        if age % 1200 == 0 {
            let mut villagers = self.social_villagers().await;
            villagers.shuffle(&mut rand::thread_rng());
            // One waiting candidate per cell bounds work even in dense trading halls.
            let mut waiting: HashMap<[i32; 3], (Villager, Vector3<f64>)> = HashMap::new();
            for (id, pos) in villagers {
                let [x, y, z] = [pos.x, pos.y, pos.z].map(|p| (p / 2.).floor() as i32);
                let mut partner = None;
                'cells: for dx in [0, -1, 1] {
                    for dy in [0, -1, 1] {
                        for dz in [0, -1, 1] {
                            let key = [x + dx, y + dy, z + dz];
                            if let Some((_, p)) = waiting.get(&key)
                                && pos.squared_distance_to_vec(*p) <= 4.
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
            if alive(&a) && alive(&b) {
                state.share(a.get_entity().entity_uuid, b.get_entity().entity_uuid);
            }
        }
        if let Err(err) = state.flush_gossip() {
            log::error!("Failed to save villager reputation: {err}");
        }
    }

    pub(crate) async fn villager_biome_at(&self, pos: BlockPos) -> super::VillagerBiome {
        let (chunk, _) = pos.chunk_and_chunk_relative_position();
        let section = (pos.0.y.div_euclid(16) + 4) as usize;
        let admin = self.admin.read().await;
        let name = admin
            .chunk_biomes
            .get(&chunk)
            .and_then(|ids| ids.get(section))
            .and_then(|id| pumpkin_registry::SYNCED_REGISTRIES.biome_name(*id))
            .unwrap_or("plains");
        super::VillagerBiome::from_biome_name(name)
    }
}
