use super::{BlockFlags, World};
use crate::{
    block::{
        fixtures::{dir, prop, state},
        spawner::MobSource,
    },
    entity::{EntityBase, ai::path::loaded_state, mob, player::Player},
    net::world_admin::AdminBlockData,
    server::Server,
};
use pumpkin_data::{
    block::Block,
    damage::DamageType,
    entity::{EffectType, EntityType},
};
use pumpkin_util::{
    Difficulty, GameMode,
    math::{position::BlockPos, vector2::Vector2},
};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, atomic::Ordering::Relaxed},
};
use tokio::sync::Mutex;

#[derive(Default)]
pub(super) struct RuleState {
    powered: Mutex<HashSet<BlockPos>>,
    spawn_update: Mutex<()>,
    next: Mutex<Schedule>,
    kills: std::sync::Mutex<HashMap<uuid::Uuid, RaidMember>>,
}
#[derive(Default)]
struct Schedule {
    trader: i64,
    patrol: i64,
    phantom: i64,
    trader_chance: u8,
    raid: Option<Raid>,
    omen_owner: Option<uuid::Uuid>,
}
pub(super) fn rand_vine_candidate(id: u16) -> bool {
    id >= Block::VINE.default_state_id.saturating_sub(31)
        && id <= Block::VINE.default_state_id.saturating_add(31)
        && Block::from_state_id(id).is_some_and(|b| b.id == Block::VINE.id)
        && rand::random::<u8>() % 4 == 0
}
impl World {
    pub(crate) async fn refresh_spawn_chunks(&self) {
        if self.dimension_type.name().path != "overworld" {
            return;
        }
        let _guard = self.rule_state.spawn_update.lock().await;
        let info = &self.level.level_info;
        let (x, z) = self
            .custom_spawn
            .load()
            .map_or((info.spawn_x, info.spawn_z), |(p, _)| (p.0.x, p.0.z));
        let radius = self
            .gamerules
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .spawn_chunk_radius
            .clamp(0, 32);
        let keys = Server::spawn_chunks_with_radius(x >> 4, z >> 4, radius);
        self.level.read_spawn_chunks(&keys).await;
    }

    pub(super) async fn spread_vine(self: &Arc<Self>, at: BlockPos, id: u16) {
        let down = at.down();
        if !self.valid_height(down.0.y) || loaded_state(self, at).await != Some(id) {
            return;
        }
        let Some(old) = loaded_state(self, down).await else {
            return;
        };
        let vine = Block::VINE;
        let mut next = if self.get_state_by_id(old).is_ok_and(|s| s.air) {
            vine.default_state_id
        } else if Block::from_state_id(old).is_some_and(|b| b.id == vine.id) {
            old
        } else {
            return;
        };
        for face in ["north", "south", "east", "west"] {
            if prop(&vine, id, face) == "true" && rand::random::<bool>() {
                next = state(&vine, next, &[(face, "true")]);
            }
        }
        if next != old && next != vine.default_state_id {
            self.replace_block_state(&down, old, next, BlockFlags::NOTIFY_ALL)
                .await;
        }
    }

    pub(super) async fn rule_sound(&self, event: i32, at: BlockPos) {
        let global = self
            .gamerules
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .global_sound_events;
        let packet = pumpkin_protocol::client::play::CWorldEvent::new(event, at, 0, global);
        if global {
            self.broadcast_packet_all(&packet).await;
        } else {
            for p in self.nearby_player_list(at.to_f64(), 64.).await {
                p.client.enqueue_packet(&packet).await;
            }
        }
    }

    pub(super) async fn tick_cramming(
        &self,
        _tick: i64,
        players: &[Arc<Player>],
        entities: &[Arc<dyn EntityBase>],
    ) {
        let cap = self
            .gamerules
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .max_entity_cramming
            .max(0) as usize;
        if cap == 0 || players.len() + entities.len() <= cap {
            return;
        }
        let mut bodies: Vec<&dyn EntityBase> = players
            .iter()
            .filter(|p| {
                p.gamemode.load() != GameMode::Spectator
                    && p.riding.load(Relaxed) < 0
                    && p.living_entity.health.load() > 0.
            })
            .map(|p| p.as_ref() as &dyn EntityBase)
            .collect();
        bodies.extend(
            entities
                .iter()
                .filter(|e| {
                    e.get_living_entity().is_some_and(|l| l.health.load() > 0.)
                        && !matches!(
                            e.get_entity().entity_type.resource_name,
                            "armor_stand" | "item_frame" | "glow_item_frame" | "painting"
                        )
                })
                .map(|e| e.as_ref()),
        );
        if bodies.len() <= cap {
            return;
        }
        let mut cells: HashMap<(i32, i32, i32), Vec<usize>> = HashMap::new();
        let mut boxes = Vec::with_capacity(bodies.len());
        for (i, e) in bodies.iter().enumerate() {
            let bb = e.get_entity().bounding_box.load();
            let p = e.get_entity().block_pos.load().0;
            cells
                .entry((p.x >> 2, p.y >> 2, p.z >> 2))
                .or_default()
                .push(i);
            boxes.push(bb);
        }
        for (i, body) in bodies.iter().enumerate() {
            if rand::random::<u8>() & 3 != 0 {
                continue;
            }
            let p = body.get_entity().block_pos.load().0;
            let mut count = 0;
            'scan: for x in (p.x >> 2) - 1..=(p.x >> 2) + 1 {
                for y in (p.y >> 2) - 1..=(p.y >> 2) + 1 {
                    for z in (p.z >> 2) - 1..=(p.z >> 2) + 1 {
                        if let Some(bucket) = cells.get(&(x, y, z)) {
                            for &j in bucket {
                                if i != j && boxes[i].intersects(&boxes[j]) {
                                    count += 1;
                                    if count >= cap {
                                        break 'scan;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if count >= cap {
                body.damage(6., DamageType::CRAMMING).await;
            }
        }
    }

    async fn command_blocks(self: &Arc<Self>, server: &Server) {
        if !pumpkin_config::BASIC_CONFIG.enable_command_block {
            return;
        }
        let blocks: HashMap<_, _> = self
            .admin
            .read()
            .await
            .blocks
            .iter()
            .filter_map(|(pos, data)| {
                if let AdminBlockData::Command {
                    command,
                    mode,
                    automatic,
                    conditional,
                    ..
                } = data
                {
                    Some((*pos, (command.clone(), *mode, *automatic, *conditional)))
                } else {
                    None
                }
            })
            .collect();
        let previous = std::mem::take(&mut *self.rule_state.powered.lock().await);
        let mut powered = HashSet::new();
        let mut visited = HashSet::new();
        let limit = self
            .gamerules
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .max_command_chain_length
            .max(0) as usize;
        for (&origin, (_, mode, auto, _)) in &blocks {
            if *mode == 2 || loaded_state(self, origin).await.is_none() {
                continue;
            }
            if !*auto
                && !crate::block::blocks::redstone::block_receives_redstone_power(self, &origin)
                    .await
            {
                continue;
            }
            powered.insert(origin);
            if *mode == 1 && previous.contains(&origin) {
                continue;
            }
            let mut at = origin;
            let mut success = false;
            for step in 0..=limit {
                let Some((line, kind, automatic, conditional)) = blocks.get(&at) else {
                    break;
                };
                if step > 0 && *kind != 2 || !visited.insert(at) {
                    break;
                }
                let Some(id) = loaded_state(self, at).await else {
                    break;
                };
                let Some(block) = Block::from_state_id(id) else {
                    break;
                };
                if !matches!(
                    block.name,
                    "command_block" | "chain_command_block" | "repeating_command_block"
                ) {
                    break;
                }
                let facing = dir(prop(&block, id, "facing"));
                let enabled = step == 0
                    || *automatic
                    || crate::block::blocks::redstone::block_receives_redstone_power(self, &at)
                        .await;
                success = enabled
                    && (!*conditional || success)
                    && !line.is_empty()
                    && crate::command::dispatcher::CommandDispatcher::run_block(
                        self.clone(),
                        at,
                        server,
                        line,
                    )
                    .await;
                at = at.offset(facing.to_offset());
            }
        }
        *self.rule_state.powered.lock().await = powered;
    }

    async fn surface_mob(
        self: &Arc<Self>,
        kind: EntityType,
        center: BlockPos,
        distance: i32,
    ) -> Option<(uuid::Uuid, f32)> {
        for _ in 0..10 {
            let r = distance.max(1);
            let off = || i32::from(rand::random::<u16>()) % (2 * r + 1) - r;
            let (dx, dz) = (off(), off());
            if dx.abs().max(dz.abs()) < distance / 2 {
                continue;
            }
            let x = center.0.x + dx;
            let z = center.0.z + dz;
            let Some(y) = self.loaded_top_block(Vector2::new(x, z)).await else {
                continue;
            };
            let feet = BlockPos::new(x, y + 1, z);
            if !self.safe_spawn_at(feet).await {
                continue;
            }
            if let Some(member) = self
                .spawn_checked_member(
                    kind,
                    feet.to_f64().add_raw(0.5, 0., 0.5),
                    MobSource::Structure,
                )
                .await
            {
                return Some(member);
            }
        }
        None
    }

    async fn warnings(self: &Arc<Self>, player: &Player, tick: i64) {
        let feet = player.living_entity.entity.block_pos.load();
        let at = if loaded_state(self, feet)
            .await
            .and_then(Block::from_state_id)
            .is_some_and(|b| b.id == Block::SCULK_SHRIEKER.id)
        {
            feet
        } else {
            feet.down()
        };
        let Some(id) = loaded_state(self, at).await else {
            return;
        };
        let touching = Block::from_state_id(id).is_some_and(|b| {
            b.id == Block::SCULK_SHRIEKER.id && prop(&b, id, "can_summon") == "true"
        });
        let last = player.on_shrieker.swap(touching, Relaxed);
        if !touching || last || player.living_entity.entity.sneaking.load(Relaxed) {
            return;
        }
        let (count, previous) = player.warning.load();
        if tick.saturating_sub(previous) < 200 {
            return;
        }
        let count = count
            .saturating_sub((tick.saturating_sub(previous) / 12000).clamp(0, 4) as u8)
            .saturating_add(1)
            .min(4);
        player.warning.store((count, tick));
        if count < 4 {
            return;
        }
        if self
            .entities
            .read()
            .await
            .of_type(EntityType::WARDEN)
            .any(|e| {
                e.get_entity()
                    .pos
                    .load()
                    .squared_distance_to_vec(at.to_f64())
                    < 48. * 48.
            })
        {
            return;
        }
        for _ in 0..20 {
            let off = || i32::from(rand::random::<u8>() % 11) - 5;
            let (x, z) = (at.0.x + off(), at.0.z + off());
            for y in (at.0.y - 6..=at.0.y + 6).rev() {
                let cell = BlockPos::new(x, y, z);
                if loaded_state(self, cell).await.is_some() && self.safe_spawn_at(cell).await {
                    if self
                        .spawn_checked_mob(
                            EntityType::WARDEN,
                            cell.to_f64().add_raw(0.5, 0., 0.5),
                            MobSource::Structure,
                        )
                        .await
                    {
                        return;
                    }
                    break;
                }
            }
        }
    }

    pub(super) async fn tick_rule_events(
        self: &Arc<Self>,
        server: &Server,
        tick: i64,
        players: &[Arc<Player>],
    ) {
        self.command_blocks(server).await;
        if self.dimension_type.name().path != "overworld" {
            return;
        }
        let rules = self
            .gamerules
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let peaceful = self.current_difficulty() == Difficulty::Peaceful;
        let eligible: Vec<_> = players
            .iter()
            .filter(|p| {
                p.has_client_loaded()
                    && p.living_entity.health.load() > 0.
                    && p.gamemode.load() != GameMode::Spectator
            })
            .collect();
        if eligible.is_empty() {
            let mut schedule = self.rule_state.next.lock().await;
            if let Some(raid) = schedule.raid.as_mut() {
                raid.close().await;
                if (raid.wave == 0 && raid.resume_omen.is_none()) || rules.disable_raids || peaceful
                {
                    schedule.raid = None;
                    schedule.omen_owner = None;
                    self.rule_state
                        .kills
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clear();
                }
            }
            return;
        }
        let center = eligible[rand::random::<usize>() % eligible.len()]
            .living_entity
            .entity
            .block_pos
            .load();
        let day = self.level_time.lock().await.time_of_day;
        let night = (13000..23000).contains(&day.rem_euclid(24000));
        let mut schedule = self.rule_state.next.lock().await;
        let waiting_for_owner = schedule
            .raid
            .as_ref()
            .is_some_and(|r| r.resume_omen.is_some() && tick < r.deadline)
            && !rules.disable_raids
            && !peaceful
            && !eligible
                .iter()
                .any(|p| Some(p.gameprofile.id) == schedule.omen_owner);
        if waiting_for_owner {
            // Leave the pending encounter in place while unrelated spawns continue.
        } else if let Some(mut raid) = schedule.raid.take() {
            if !rules.disable_raids
                && !peaceful
                && let Some(left) = raid.resume_omen
            {
                if let Some(owner) = eligible
                    .iter()
                    .find(|p| Some(p.gameprofile.id) == schedule.omen_owner)
                {
                    raid.resume_omen = None;
                    raid.when = tick + left;
                    raid.deadline = raid.when + 48000;
                    if left > 0 {
                        owner
                            .receive_effect(EffectType::RaidOmen, left as i32, raid.amplifier, 1.)
                            .await;
                    }
                }
            }
            let cancelled = raid.resume_omen.is_some()
                || rules.disable_raids
                || peaceful
                || if tick < raid.when && raid.wave == 0 {
                    match eligible
                        .iter()
                        .find(|p| Some(p.gameprofile.id) == schedule.omen_owner)
                    {
                        Some(p) => !p.living_entity.has_effect(EffectType::RaidOmen).await,
                        None => true,
                    }
                } else {
                    false
                };
            if cancelled || (tick % 20 == 0 && !self.advance_raid(&mut raid, tick, &eligible).await)
            {
                raid.close().await;
                self.rule_state
                    .kills
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clear();
                schedule.omen_owner = None;
            } else {
                schedule.raid = Some(raid);
            }
        } else if tick % 20 == 0 && !rules.disable_raids && !peaceful {
            for p in &eligible {
                if !p.living_entity.has_effect(EffectType::BadOmen).await {
                    continue;
                }
                let pos = p.position();
                if !self
                    .entities
                    .read()
                    .await
                    .of_type(EntityType::VILLAGER)
                    .any(|e| e.get_entity().pos.load().squared_distance_to_vec(pos) < 32. * 32.)
                {
                    continue;
                }
                let effect = p
                    .living_entity
                    .active_effects
                    .lock()
                    .await
                    .remove(&EffectType::BadOmen);
                if let Some(effect) = effect {
                    p.remove_visual(EffectType::BadOmen).await;
                    p.receive_effect(EffectType::RaidOmen, 600, effect.amplifier, 1.)
                        .await;
                    schedule.omen_owner = Some(p.gameprofile.id);
                    schedule.raid = Some(Raid::new(
                        p.living_entity.entity.block_pos.load(),
                        tick,
                        effect.amplifier,
                    ));
                    break;
                }
            }
        }
        if !rules.do_mob_spawning {
            return;
        }
        if rules.do_warden_spawning && !peaceful {
            for p in &eligible {
                if matches!(p.gamemode.load(), GameMode::Survival | GameMode::Adventure) {
                    self.warnings(p, tick).await;
                }
            }
        }
        if rules.do_trader_spawning {
            if schedule.trader == 0 {
                schedule.trader = tick + 24000;
            }
            if tick >= schedule.trader {
                schedule.trader = tick + 24000;
                let chance = schedule.trader_chance.max(25);
                schedule.trader_chance = (chance + 25).min(75);
                if rand::random::<u8>() % 100 < chance
                    && rand::random::<u8>() % 10 == 0
                    && self
                        .surface_mob(EntityType::WANDERING_TRADER, center, 48)
                        .await
                        .is_some()
                {
                    schedule.trader_chance = 25;
                }
            }
        }
        if peaceful {
            return;
        }
        if rules.do_patrol_spawning && tick >= schedule.patrol {
            schedule.patrol = tick + 12000 + i64::from(rand::random::<u16>() % 1200);
            if day >= 120000
                && day.rem_euclid(24000) < 12000
                && rand::random::<u8>() % 5 == 0
                && !self
                    .entities
                    .read()
                    .await
                    .of_type(EntityType::VILLAGER)
                    .any(|e| {
                        e.get_entity()
                            .pos
                            .load()
                            .squared_distance_to_vec(center.to_f64())
                            < 32. * 32.
                    })
            {
                for _ in 0..4 {
                    self.surface_mob(EntityType::PILLAGER, center, 48).await;
                }
            }
        }
        if rules.do_insomnia && tick >= schedule.phantom {
            schedule.phantom = tick + 1200 + i64::from(rand::random::<u16>() % 1200);
            if night || self.weather.lock().await.thundering {
                for p in eligible {
                    let rest = p.rest_ticks.load(Relaxed);
                    let at = p.living_entity.entity.block_pos.load();
                    if rest <= 72000
                        || rand::random::<u32>() % rest <= 72000
                        || at.0.y < 63
                        || self
                            .loaded_top_block(Vector2::new(at.0.x, at.0.z))
                            .await
                            .is_none_or(|y| y > at.0.y)
                    {
                        continue;
                    }
                    let n = match self.current_difficulty() {
                        Difficulty::Hard => 4,
                        Difficulty::Normal => 3,
                        _ => 2,
                    };
                    for _ in 0..=rand::random::<u8>() % n {
                        let offset = || f64::from(rand::random::<u8>() % 21) - 10.;
                        let point = at
                            .to_f64()
                            .add_raw(offset(), 20. + offset() * 0.5, offset());
                        if point.y >= 319.
                            || !loaded_state(self, BlockPos::floored(point.x, point.y, point.z))
                                .await
                                .is_some_and(|id| self.get_state_by_id(id).is_ok_and(|s| s.air))
                        {
                            continue;
                        }
                        let phantom = mob::from_type(EntityType::PHANTOM, point, self).await;
                        self.spawn_entity(phantom).await;
                    }
                }
            }
        }
    }
}

use super::bossbar::{Bossbar, BossbarColor};
use pumpkin_util::text::TextComponent;
use uuid::Uuid;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) enum RaidMember {
    Alive,
    Dead(Option<Uuid>),
}

struct Raid {
    center: BlockPos,
    when: i64,
    wave: usize,
    amplifier: u8,
    deadline: i64,
    finished: Option<i64>,
    bar: Bossbar,
    viewers: HashMap<Uuid, std::sync::Weak<Player>>,
    members: HashSet<Uuid>,
    total_health: f32,
    heroes: HashSet<Uuid>,
    retries: u8,
    victory: bool,
    resume_omen: Option<i64>,
}

impl Raid {
    fn new(center: BlockPos, tick: i64, amplifier: u8) -> Self {
        let mut bar = Bossbar::new(TextComponent::translate("event.minecraft.raid", []));
        bar.color = BossbarColor::Red;
        Self {
            center,
            when: tick + 600,
            wave: 0,
            amplifier: amplifier.min(4),
            deadline: tick + 48600,
            finished: None,
            bar,
            viewers: HashMap::new(),
            members: HashSet::new(),
            total_health: 0.,
            heroes: HashSet::new(),
            retries: 0,
            victory: false,
            resume_omen: None,
        }
    }

    async fn close(&mut self) {
        for (_, old) in self.viewers.drain() {
            if let Some(p) = old.upgrade() {
                p.remove_bossbar(self.bar.uuid).await;
            }
        }
    }

    async fn sync(&mut self, players: &[&Arc<Player>], progress: f32, title: Option<&'static str>) {
        let mut old = std::mem::take(&mut self.viewers);
        self.bar.health = progress.clamp(0., 1.);
        if let Some(key) = title {
            self.bar.title = TextComponent::translate(key, []);
        }
        for &p in players {
            if p.position().squared_distance_to_vec(self.center.to_f64()) >= 96. * 96. {
                continue;
            }
            let id = p.gameprofile.id;
            let weak = Arc::downgrade(p);
            if old.remove(&id).is_some_and(|w| w.ptr_eq(&weak)) {
                p.update_bossbar_health(&self.bar.uuid, self.bar.health)
                    .await;
                if title.is_some() {
                    p.update_bossbar_title(&self.bar.uuid, self.bar.title.clone())
                        .await;
                }
            } else {
                p.send_bossbar(&self.bar).await;
            }
            self.viewers.insert(id, weak);
        }
        for (_, w) in old {
            if let Some(p) = w.upgrade() {
                p.remove_bossbar(self.bar.uuid).await;
            }
        }
    }
}

impl World {
    pub(crate) fn record_raider_death(&self, member: Uuid, killer: Option<Uuid>) {
        if let Some(entry) = self
            .rule_state
            .kills
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(&member)
        {
            *entry = RaidMember::Dead(killer);
        }
    }

    async fn advance_raid(
        self: &Arc<Self>,
        raid: &mut Raid,
        tick: i64,
        players: &[&Arc<Player>],
    ) -> bool {
        let at = raid.center;
        if let Some(end) = raid.finished {
            if tick >= end {
                return false;
            }
            raid.sync(players, 0., None).await;
            return true;
        }
        if tick >= raid.deadline {
            return false;
        }
        if !players
            .iter()
            .any(|p| p.position().squared_distance_to_vec(at.to_f64()) < 96. * 96.)
        {
            raid.close().await;
            return true;
        }
        if tick < raid.when && raid.wave == 0 {
            return true;
        }
        let mut hp = 0.;
        let mut dying = false;
        let village = {
            let entities = self.entities.read().await;
            for id in &raid.members {
                if let Some(l) = entities.get(id).and_then(|e| e.get_living_entity()) {
                    let health = l.health.load();
                    dying |= health <= 0. && l.death_time.load(Relaxed) == 0;
                    hp += health.max(0.);
                }
            }
            entities.of_type(EntityType::VILLAGER).any(|e| {
                e.get_entity()
                    .pos
                    .load()
                    .squared_distance_to_vec(at.to_f64())
                    < 64. * 64.
                    && e.get_living_entity().is_some_and(|l| l.health.load() > 0.)
            })
        };
        if !village {
            if raid.wave == 0 {
                return false;
            }
            raid.finished = Some(tick + 600);
            raid.sync(players, 0., Some("event.minecraft.raid.defeat.full"))
                .await;
            return true;
        }
        if hp > 0. || dying {
            raid.sync(players, hp / raid.total_health.max(1.), None)
                .await;
            return true;
        }
        let waves = match self.current_difficulty() {
            Difficulty::Hard => 7,
            Difficulty::Normal => 5,
            _ => 3,
        };
        if !raid.members.is_empty() {
            let credited: Vec<_> = {
                let mut kills = self
                    .rule_state
                    .kills
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                // A missing entity can be in an unloaded chunk. Never grant victory for unloading.
                if raid
                    .members
                    .iter()
                    .any(|id| !matches!(kills.get(id), Some(RaidMember::Dead(_))))
                {
                    return true;
                }
                raid.members
                    .drain()
                    .filter_map(|id| match kills.remove(&id) {
                        Some(RaidMember::Dead(killer)) => killer,
                        _ => None,
                    })
                    .collect()
            };
            raid.heroes.extend(credited);
            if raid.wave >= waves + usize::from(raid.amplifier > 0) {
                raid.finished = Some(tick + 600);
                raid.victory = true;
                for p in players {
                    if raid.heroes.contains(&p.gameprofile.id) {
                        p.grant_advancement("minecraft:adventure/hero_of_the_village", "event")
                            .await;
                        p.receive_effect(EffectType::HeroOfTheVillage, 48000, raid.amplifier, 1.)
                            .await;
                    }
                }
                raid.sync(players, 0., Some("event.minecraft.raid.victory.full"))
                    .await;
                return true;
            }
            raid.when = tick + 300;
        }
        if tick < raid.when {
            raid.sync(players, 1. - (raid.when - tick) as f32 / 300., None)
                .await;
            return true;
        }
        let index = (raid.wave + 1).min(waves);
        raid.total_health = 0.;
        let groups = [
            (EntityType::PILLAGER, [0, 4, 3, 3, 4, 4, 4, 2]),
            (EntityType::VINDICATOR, [0, 0, 2, 0, 1, 4, 2, 5]),
            (EntityType::WITCH, [0, 0, 0, 0, 3, 0, 0, 1]),
            (EntityType::EVOKER, [0, 0, 0, 0, 0, 1, 1, 2]),
            (EntityType::RAVAGER, [0, 0, 0, 1, 0, 1, 0, 2]),
        ];
        for (kind, counts) in groups {
            for _ in 0..counts[index] {
                if let Some((id, health)) = self.surface_mob(kind, at, 48).await {
                    raid.members.insert(id);
                    raid.total_health += health;
                    self.rule_state
                        .kills
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(id, RaidMember::Alive);
                }
            }
        }
        if raid.members.is_empty() {
            raid.retries += 1;
            raid.when = tick + 40;
            return raid.retries < 5;
        }
        raid.retries = 0;
        raid.wave += 1;
        raid.sync(players, 1., None).await;
        self.play_sound(
            pumpkin_data::sound::Sound::EventRaidHorn,
            pumpkin_data::sound::SoundCategory::Hostile,
            &at.to_f64(),
        )
        .await;
        true
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct RaidSave {
    center: [i32; 3],
    wave: usize,
    amplifier: u8,
    next_in: i64,
    expires_in: i64,
    finished_in: Option<i64>,
    victory: bool,
    owner: Option<Uuid>,
    total_health: f32,
    retries: u8,
    heroes: HashSet<Uuid>,
    pub(crate) members: HashMap<Uuid, RaidMember>,
}

impl World {
    pub(crate) async fn snapshot_raid(&self) -> Option<RaidSave> {
        let schedule = self.rule_state.next.lock().await;
        let raid = schedule.raid.as_ref()?;
        let tick = self.level_time.lock().await.world_age;
        let pos = raid.center.0;
        let mut members = self
            .rule_state
            .kills
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        members.retain(|id, _| raid.members.contains(id));
        if raid.finished.is_some() {
            members.clear();
        }
        Some(RaidSave {
            center: [pos.x, pos.y, pos.z],
            wave: raid.wave,
            amplifier: raid.amplifier,
            next_in: raid
                .resume_omen
                .unwrap_or_else(|| raid.when.saturating_sub(tick).clamp(0, 600)),
            expires_in: raid.deadline.saturating_sub(tick).clamp(0, 48600),
            finished_in: raid.finished.map(|t| t.saturating_sub(tick).clamp(0, 600)),
            victory: raid.victory,
            owner: schedule.omen_owner,
            total_health: raid.total_health,
            retries: raid.retries,
            heroes: raid.heroes.clone(),
            members,
        })
    }

    pub(crate) async fn restore_raid(&self, saved: RaidSave) -> std::io::Result<()> {
        let [x, y, z] = saved.center;
        if self.dimension_type.name().path != "overworld"
            || !self.valid_height(y)
            || x.unsigned_abs() > 30_000_000
            || z.unsigned_abs() > 30_000_000
            || saved.wave > 8
            || saved.amplifier > 4
            || saved.retries >= 5
            || saved.members.len() > 64
            || saved.heroes.len() > 512
            || saved.total_health < 0.
            || !saved.total_health.is_finite()
            || !(0..=600).contains(&saved.next_in)
            || !(0..=48600).contains(&saved.expires_in)
            || saved.finished_in.is_some_and(|n| !(0..=600).contains(&n))
            || (saved.wave == 0 && (saved.owner.is_none() || !saved.members.is_empty()))
            || (saved.victory && saved.finished_in.is_none())
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Invalid raid snapshot",
            ));
        }
        let tick = self.level_time.lock().await.world_age;
        let mut raid = Raid::new(BlockPos::new(x, y, z), tick, saved.amplifier);
        raid.wave = saved.wave;
        raid.when = tick + saved.next_in;
        raid.deadline = tick + saved.expires_in;
        raid.finished = saved.finished_in.map(|left| tick + left);
        raid.victory = saved.victory;
        raid.total_health = saved.total_health;
        raid.heroes = saved.heroes;
        raid.retries = saved.retries;
        raid.members = saved.members.keys().copied().collect();
        if saved.wave == 0 {
            raid.resume_omen = Some(saved.next_in);
        }
        if raid.finished.is_some() {
            raid.bar.title = TextComponent::translate(
                if saved.victory {
                    "event.minecraft.raid.victory.full"
                } else {
                    "event.minecraft.raid.defeat.full"
                },
                [],
            );
        }
        let mut schedule = self.rule_state.next.lock().await;
        schedule.omen_owner = saved.owner;
        schedule.raid = Some(raid);
        *self
            .rule_state
            .kills
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = saved.members;
        Ok(())
    }
}
