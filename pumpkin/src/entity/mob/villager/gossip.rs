use super::{Profession, VillagerManager, VillagerRecord, World};
use crate::entity::{ai::goal::target_goal::visible, living::LivingEntity};
use pumpkin_data::entity::EntityType;
use pumpkin_util::math::{position::BlockPos, vector3::Vector3};
use rand::{Rng, seq::SliceRandom};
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
        // Sample with replacement by absolute reputation before transfer losses.
        // Repeated picks of the same entry only transfer it once.
        let mut total = 0u64;
        let mut entries = Vec::new();
        let mut add = |id, kind, value: u8, weight: u64, loss: u8| {
            if value >= 2 {
                total += u64::from(value) * weight;
                entries.push((total, (id, kind, value.saturating_sub(loss))));
            }
        };
        for (&id, g) in &self.gossip {
            add(id, News::Cure, g.positive, 1, 5);
            add(id, News::Hit, g.hurt, 1, 20);
            add(id, News::Kill, g.killed, 5, 10);
        }
        for (&id, &value) in &self.trading {
            add(id, News::Trade, value, 1, 20);
        }
        if total == 0 {
            return vec![];
        }
        let mut selected = Vec::with_capacity(10);
        let mut rng = rand::thread_rng();
        for _ in 0..10 {
            let pick = rng.gen_range(0..total);
            let index = entries.partition_point(|(end, _)| *end <= pick);
            if entries[index].1.2 >= 2 && !selected.contains(&index) {
                selected.push(index);
            }
        }
        selected.into_iter().map(|i| entries[i].1).collect()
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
        let entities = self.entities.read().await;
        entities
            .villagers()
            .iter()
            .filter_map(|uuid| {
                let mob = entities.get(uuid)?;
                let e = mob.get_entity();
                (mob.get_living_entity()?.health.load() > 0.)
                    .then(|| (mob.clone(), e.pos.load().add_raw(0., 1.5, 0.)))
            })
            .collect()
    }

    async fn loaded_bells_near(
        &self,
        center: pumpkin_util::math::vector2::Vector2<i32>,
    ) -> Vec<BlockPos> {
        use pumpkin_data::block::Block;
        use pumpkin_world::chunk::SubchunkRef;
        let Some((first, last)) = Block::BELL.states.first().zip(Block::BELL.states.last()) else {
            return Vec::new();
        };
        let range = first.id..=last.id;
        let mut bells = Vec::new();
        for dx in -1..=1 {
            for dz in -1..=1 {
                let key = pumpkin_util::math::vector2::Vector2::new(center.x + dx, center.z + dz);
                let Some(chunk) = self.level.try_get_chunk(key).map(|c| c.value().clone()) else {
                    continue;
                };
                let guard = chunk.read().await;
                for sec in 0..pumpkin_world::chunk::SUBCHUNKS_COUNT {
                    match guard.blocks.subchunk(sec) {
                        SubchunkRef::Homogeneous(id) => {
                            if range.contains(&id) {
                                bells.push(BlockPos::new(
                                    key.x * 16 + 8,
                                    sec as i32 * 16 - 64,
                                    key.z * 16 + 8,
                                ));
                            }
                        }
                        SubchunkRef::Heterogeneous(arr) => {
                            let base_y = sec as i32 * 16 - 64;
                            for (idx, &id) in arr.iter().enumerate() {
                                if range.contains(&id) {
                                    let ly = (idx / 256) as i32;
                                    let rem = idx % 256;
                                    let lz = (rem / 16) as i32;
                                    let lx = (rem % 16) as i32;
                                    bells.push(BlockPos::new(
                                        key.x * 16 + lx,
                                        base_y + ly,
                                        key.z * 16 + lz,
                                    ));
                                }
                            }
                        }
                    }
                }
            }
        }
        bells
    }

    pub(super) async fn tick_reputation(&self, age: i64, day_time: i64) {
        let mut pairs = Vec::new();
        let hour = day_time.rem_euclid(24000);
        // During vanilla meeting hours (9000..12000), idle adult villagers walk toward a nearby loaded bell.
        if age % 100 == 0 && (9000..12000).contains(&hour) {
            let villagers = self.social_villagers().await;
            if !villagers.is_empty() {
                let mut bell_cache: HashMap<
                    pumpkin_util::math::vector2::Vector2<i32>,
                    Vec<BlockPos>,
                > = HashMap::new();
                for (v, eye_pos) in villagers {
                    let e = v.get_entity();
                    if e.item_traits.get().is_some_and(|t| t.no_ai) {
                        continue;
                    }
                    let Some(mob) = v.mob() else {
                        continue;
                    };
                    if !mob.animal.try_lock().is_ok_and(|a| a.age >= 0) {
                        continue;
                    }
                    let pos = e.pos.load();
                    let chunk = e.chunk_pos.load();
                    let bells = if let Some(cached) = bell_cache.get(&chunk) {
                        cached
                    } else {
                        let found = self.loaded_bells_near(chunk).await;
                        bell_cache.entry(chunk).or_insert(found)
                    };
                    let mut best: Option<(Vector3<f64>, f64)> = None;
                    for &bell in bells {
                        let bpos = bell.0.to_f64().add_raw(0.5, 0., 0.5);
                        if (bpos.x - pos.x).abs() <= 16.
                            && (bpos.z - pos.z).abs() <= 16.
                            && (bpos.y - pos.y).abs() <= 4.
                        {
                            let d = pos.squared_distance_to_vec(bpos);
                            if d > 4. && best.is_none_or(|(_, bd)| d < bd) {
                                best = Some((bpos, d));
                            }
                        }
                    }
                    if let Some((dest, _)) = best
                        && let Ok(mut nav) = mob.navigator.try_lock()
                        && nav.is_idle()
                    {
                        nav.set_progress(crate::entity::ai::path::NavigatorGoal {
                            current_progress: Vector3::new(pos.x, eye_pos.y - 1.5, pos.z),
                            destination: dest,
                            speed: 0.16,
                        });
                    }
                }
            }
        }
        // Adults socialize while idle or meeting, never during work or rest.
        if age % 1200 == 0 && (hour < 2000 || (9000..12000).contains(&hour)) {
            let mut villagers = self.social_villagers().await;
            // Skip children and busy mobs without waiting on other interactions.
            villagers.retain(|(v, _)| {
                v.mob()
                    .is_some_and(|mob| mob.animal.try_lock().is_ok_and(|a| a.age >= 0))
            });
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
