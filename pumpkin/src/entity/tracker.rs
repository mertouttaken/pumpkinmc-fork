use super::{Entity, EntityBase, player::Player};
use crate::world::World;
use bytes::Bytes;
use pumpkin_config::advanced_config;
use pumpkin_data::entity::EntityType;
use pumpkin_protocol::{
    ClientPacket,
    client::play::{CRemoveEntities, CSetEntityMetadata},
};
use pumpkin_util::math::vector3::Vector3;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, Weak},
};
type Viewers = HashMap<usize, Weak<Player>>;
#[derive(Default)]
pub(super) struct Tracker {
    viewers: Mutex<Viewers>,
    metadata: Mutex<HashMap<u8, Vec<u8>>>,
}
impl Entity {
    pub(crate) fn tracked_by(&self, p: &Player) -> bool {
        self.tracker
            .viewers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(&p.client.id)
    }
    pub(crate) fn forget_viewer(&self, id: usize) {
        self.tracker
            .viewers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
    }

    pub(crate) fn tracking_distance(&self) -> i32 {
        let cfg = &advanced_config().entity_tracking_range;
        let name = self.entity_type.resource_name;
        if super::riding::vehicle(name) {
            cfg.vehicles
        } else if super::animals::animal_kind(name) {
            cfg.animals
        } else if super::animals::frame(name) || name == "armor_stand" {
            cfg.displays
        } else if matches!(name, "item" | "experience_orb") {
            cfg.items
        } else if self.entity_type.max_health.is_some() {
            cfg.monsters
        } else {
            cfg.other
        }
    }
    pub(super) fn remember(&self, buf: &[u8]) {
        if self.entity_type != EntityType::PLAYER && !buf.is_empty() {
            self.tracker
                .metadata
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(buf[0], buf.to_vec());
        }
    }
    #[inline]
    pub(crate) fn has_viewers(&self) -> bool {
        !self
            .tracker
            .viewers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
    }

    pub(crate) async fn tracked_self<P: ClientPacket>(&self, packet: &P) {
        if self.entity_type == EntityType::PLAYER {
            let world = self.world.read().await.clone();
            world.broadcast_packet_all(packet).await;
            return;
        }
        self.send_to_viewers(packet).await;
    }

    async fn send_to_viewers<P: ClientPacket>(&self, packet: &P) {
        let mut inline: [Option<Arc<Player>>; 4] = [None, None, None, None];
        let mut inline_len = 0usize;
        let mut overflow: Vec<Arc<Player>> = Vec::new();
        {
            let viewers = self
                .tracker
                .viewers
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if viewers.is_empty() {
                return;
            }
            for weak in viewers.values() {
                if let Some(p) = weak.upgrade() {
                    if inline_len < inline.len() {
                        inline[inline_len] = Some(p);
                        inline_len += 1;
                    } else {
                        overflow.push(p);
                    }
                }
            }
        }
        if inline_len == 0 {
            return;
        }
        let mut raw = Vec::with_capacity(32);
        if let Err(e) = packet.write(&mut raw) {
            log::error!("Entity packet encoding failed: {e}");
            return;
        }
        let data = Bytes::from(raw);
        for p in inline.into_iter().take(inline_len).flatten() {
            p.client.enqueue_packet_data(data.clone()).await;
        }
        for p in overflow {
            p.client.enqueue_packet_data(data.clone()).await;
        }
    }

    pub(crate) async fn tracked<P: ClientPacket>(&self, world: &World, packet: &P) {
        if self.entity_type == EntityType::PLAYER {
            world.broadcast_packet_all(packet).await;
            return;
        }
        self.send_to_viewers(packet).await;
    }
    pub(crate) async fn forget_all(&self) {
        let viewers = std::mem::take(
            &mut *self
                .tracker
                .viewers
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        );
        for p in viewers.into_values().filter_map(|v| v.upgrade()) {
            p.client
                .enqueue_packet(&CRemoveEntities::new(&[self.entity_id.into()]))
                .await;
        }
    }
}
fn visible_at(
    e: &Entity,
    p: &Player,
    pos: Vector3<f64>,
    base_distance: i32,
    tracked: bool,
) -> bool {
    let cfg = &advanced_config().entity_tracking_range;
    if !cfg.enabled
        || p.camera.load() == Some((e.entity_uuid, e.entity_id))
        || p.riding.load(std::sync::atomic::Ordering::Relaxed) == e.entity_id
    {
        return true;
    }
    let here = p.position();
    let distance = f64::from(base_distance + if tracked { cfg.hysteresis } else { 0 });
    let area = p.watched_section.load();
    let x = pos.x.floor() as i32 >> 4;
    let z = pos.z.floor() as i32 >> 4;
    (here.x - pos.x).abs() <= distance
        && (here.z - pos.z).abs() <= distance
        && area.is_within_distance(x, z)
}
fn visible(e: &Entity, p: &Player, tracked: bool) -> bool {
    visible_at(e, p, e.pos.load(), e.tracking_distance(), tracked)
}
pub(crate) async fn watch(t: &dyn EntityBase, p: &Arc<Player>, replay: bool) {
    let e = t.get_entity();
    if !visible(e, p, false) {
        return;
    }
    if e.tracker
        .viewers
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(p.client.id, Arc::downgrade(p))
        .is_some()
    {
        return;
    }
    if let Some(packet) = t.orb_packet() {
        p.client.enqueue_packet(&packet).await;
        return;
    }
    if !p
        .client
        .spawn_bundle(e.spawn_frames(t.get_living_entity()).await)
        .await
    {
        e.forget_viewer(p.client.id);
        return;
    }
    if !replay {
        return;
    }
    let values: Vec<_> = e
        .tracker
        .metadata
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .cloned()
        .collect();
    if !values.is_empty() {
        let mut buf: Vec<u8> = values.into_iter().flatten().collect();
        buf.push(255);
        p.client
            .enqueue_packet(&CSetEntityMetadata::new(e.entity_id.into(), buf))
            .await;
    }
    if let Some(m) = t.mob() {
        m.send_state(p).await;
        let (packet, fuse) = {
            let r = m.ride.lock().await;
            (
                (!r.seats.is_empty()).then(|| r.packet(e.entity_id)),
                r.replay_fuse(),
            )
        };
        // Status 10 starts the local animation only. The server owns the remaining ticks.
        if fuse
            && e.entity_type == pumpkin_data::entity::EntityType::TNT_MINECART
            && pumpkin_config::advanced_config()
                .minecarts
                .enabled("tnt_minecart")
        {
            p.client
                .enqueue_packet(&pumpkin_protocol::client::play::CEntityStatus::new(
                    e.entity_id,
                    10,
                ))
                .await;
        }
        if let Some(packet) = packet {
            p.client.enqueue_packet(&packet).await;
        }
    }
}
impl World {
    pub(crate) async fn refresh_viewers(
        &self,
        entities: &[Arc<dyn EntityBase>],
        active_players: &[Arc<Player>],
    ) {
        let players: Vec<&Arc<Player>> = active_players
            .iter()
            .filter(|p| p.has_client_loaded())
            .collect();
        let cfg = &advanced_config().entity_tracking_range;
        let use_grid = cfg.enabled && players.len() >= 8;
        let mut grid: HashMap<(i32, i32), Vec<&Arc<Player>>> = HashMap::new();
        if use_grid {
            for &p in &players {
                let pos = p.position();
                grid.entry((cell(pos.x), cell(pos.z))).or_default().push(p);
            }
        }
        let mut gone: HashMap<usize, (Arc<Player>, Vec<pumpkin_protocol::codec::var_int::VarInt>)> =
            HashMap::new();
        let mut known = HashSet::new();
        for target in entities {
            let e = target.get_entity();
            let base_dist = e.tracking_distance();
            let pos = e.pos.load();
            known.clear();
            e.tracker
                .viewers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|&id, weak| {
                    let Some(p) = weak.upgrade() else {
                        return false;
                    };
                    if p.client.closed.load(std::sync::atomic::Ordering::Relaxed) {
                        return false;
                    }
                    if visible_at(e, &p, pos, base_dist, true) {
                        known.insert(id);
                        true
                    } else {
                        gone.entry(id)
                            .or_insert_with(|| (p, vec![]))
                            .1
                            .push(e.entity_id.into());
                        false
                    }
                });
            if players.is_empty() {
                continue;
            }
            if !use_grid {
                for &p in &players {
                    if !known.contains(&p.client.id) {
                        watch(target.as_ref(), p, true).await;
                    }
                }
            } else {
                let range = f64::from(base_dist);
                for x in cell(pos.x - range)..=cell(pos.x + range) {
                    for z in cell(pos.z - range)..=cell(pos.z + range) {
                        if let Some(group) = grid.get(&(x, z)) {
                            for &p in group {
                                if !known.contains(&p.client.id) {
                                    watch(target.as_ref(), p, true).await;
                                }
                            }
                        }
                    }
                }
            }
        }
        for (_, (p, ids)) in gone {
            p.client.enqueue_packet(&CRemoveEntities::new(&ids)).await;
        }
    }
}
/// Index only the existing tick snapshot. Live player interactions still read
/// current positions. Small populations and broad ranges use a linear scan.
pub(crate) struct ActivationPlayers {
    positions: Vec<Vector3<f64>>,
    grid: HashMap<(i32, i32), Vec<usize>>,
}

fn cell(v: f64) -> i32 {
    (v.floor() as i32) >> 6
}

impl ActivationPlayers {
    pub(crate) fn new(positions: Vec<Vector3<f64>>) -> Self {
        let mut grid = HashMap::<_, Vec<usize>>::new();
        let ranges = &advanced_config().entity_activation_range;
        if positions.len() >= 32 && (ranges.animals != 0 || ranges.monsters != 0) {
            for (i, p) in positions.iter().enumerate() {
                grid.entry((cell(p.x), cell(p.z))).or_default().push(i);
            }
        }
        Self { positions, grid }
    }

    fn within(&self, pos: Vector3<f64>, range: f64) -> bool {
        let range_sq = range * range;
        let close = |p: &Vector3<f64>| p.squared_distance_to_vec(pos) <= range_sq;
        if !self.grid.is_empty() {
            let (x0, x1) = (cell(pos.x - range), cell(pos.x + range));
            let (z0, z1) = (cell(pos.z - range), cell(pos.z + range));
            let cells = (i64::from(x1) - i64::from(x0) + 1) * (i64::from(z1) - i64::from(z0) + 1);
            if cells <= 16 {
                for x in x0..=x1 {
                    for z in z0..=z1 {
                        if let Some(indices) = self.grid.get(&(x, z))
                            && indices.iter().any(|&i| close(&self.positions[i]))
                        {
                            return true;
                        }
                    }
                }
                return false;
            }
        }
        self.positions.iter().any(close)
    }
}

pub(crate) fn active(t: &dyn EntityBase, tick: i64, player_positions: &ActivationPlayers) -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    let Some(m) = t.mob() else {
        return true;
    };
    let e = t.get_entity();
    let name = e.entity_type.resource_name;
    if e.has_leash.load(Relaxed)
        || m.has_riders.load(Relaxed)
        || m.living_entity.health.load() <= 0.
        || !e.on_ground.load(Relaxed)
    {
        return true;
    }
    let cfg = advanced_config();
    let a = &cfg.entity_activation_range;
    let w = &cfg.wake_up_inactive;
    let (range, every, duration) = if super::animals::animal_kind(name) {
        (a.animals, w.animals_every, w.animals_for)
    } else if super::ai::goal::target_goal::TargetGoal::range_for(name).is_some() {
        (a.monsters, w.monsters_every, w.monsters_for)
    } else {
        return true;
    };
    if range == 0 {
        return true;
    }
    player_positions.within(e.pos.load(), f64::from(range))
        || (every > 0
            && (tick + i64::from(e.entity_id)).rem_euclid(i64::from(every)) < i64::from(duration))
}
impl World {
    pub(crate) async fn merge_drop(&self, t: &dyn EntityBase) -> bool {
        let cfg = &advanced_config().merge_radius;
        let radius = if t.dropped_item().is_some() {
            cfg.item
        } else if t.exp_orb().is_some() {
            cfg.exp
        } else {
            return false;
        };
        if radius == 0. {
            return false;
        }
        let e = t.get_entity();
        let pos = e.pos.load();
        let radius_sq = radius * radius;
        let candidates: Vec<_> = {
            let entities = self.entities.read().await;
            let bucket = if let Some(item) = t.dropped_item() {
                let Some(matches) = entities.drops_by_item(item.item_id()) else {
                    return false;
                };
                matches
            } else {
                entities.exp_orbs()
            };
            bucket
                .iter()
                .filter_map(|uuid| entities.get(uuid))
                .filter(|other| {
                    let o = other.get_entity();
                    o.entity_id != e.entity_id
                        && o.pos.load().squared_distance_to_vec(pos) <= radius_sq
                })
                .cloned()
                .collect()
        };
        for other in candidates {
            if let (Some(a), Some(b)) = (other.dropped_item(), t.dropped_item())
                && a.absorb(b).await
            {
                return true;
            }
            if let (Some(a), Some(b)) = (other.exp_orb(), t.exp_orb())
                && a.absorb(b)
            {
                return true;
            }
        }
        false
    }
}
