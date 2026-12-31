use super::{Entity, EntityBase, player::Player};
use crate::world::World;
use bytes::Bytes;
use pumpkin_config::{EntityTrackingRange, advanced_config};
use pumpkin_data::entity::EntityType;
use pumpkin_protocol::{
    ClientPacket,
    client::play::{CRemoveEntities, CSetEntityMetadata},
    codec::var_int::VarInt,
};
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::cylindrical_chunk_iterator::Cylindrical;
use std::{
    collections::HashMap,
    sync::{
        Arc, LazyLock, Mutex, Weak,
        atomic::{AtomicUsize, Ordering},
    },
};
use uuid::Uuid;

type Viewers = Vec<(usize, Weak<Player>)>;

#[derive(Clone, Copy)]
enum TrackingKind {
    Vehicle,
    Animal,
    Display,
    Item,
    Monster,
    Other,
}

#[derive(Clone, Copy)]
enum ActivationKind {
    Animal,
    Monster,
    Always,
}

#[derive(Clone, Copy)]
struct EntityClass {
    tracking: TrackingKind,
    activation: ActivationKind,
}

impl EntityClass {
    fn classify(entity_type: EntityType) -> Self {
        let name = entity_type.resource_name;
        let is_animal = super::animals::animal_kind(name);
        let tracking = if super::riding::vehicle(name) {
            TrackingKind::Vehicle
        } else if is_animal {
            TrackingKind::Animal
        } else if super::animals::frame(name) || name == "armor_stand" {
            TrackingKind::Display
        } else if matches!(name, "item" | "experience_orb") {
            TrackingKind::Item
        } else if entity_type.max_health.is_some() {
            TrackingKind::Monster
        } else {
            TrackingKind::Other
        };
        let activation = if is_animal {
            ActivationKind::Animal
        } else if super::ai::goal::target_goal::TargetGoal::range_for(name).is_some() {
            ActivationKind::Monster
        } else {
            ActivationKind::Always
        };
        Self {
            tracking,
            activation,
        }
    }

    #[inline]
    fn tracking_distance(self, cfg: &EntityTrackingRange) -> i32 {
        match self.tracking {
            TrackingKind::Vehicle => cfg.vehicles,
            TrackingKind::Animal => cfg.animals,
            TrackingKind::Display => cfg.displays,
            TrackingKind::Item => cfg.items,
            TrackingKind::Monster => cfg.monsters,
            TrackingKind::Other => cfg.other,
        }
    }
}

static ENTITY_CLASSES: LazyLock<Vec<EntityClass>> = LazyLock::new(|| {
    let mut table = Vec::new();
    let mut id = 0u16;
    while let Some(entity_type) = EntityType::from_raw(id) {
        table.push(EntityClass::classify(entity_type));
        let Some(next) = id.checked_add(1) else {
            break;
        };
        id = next;
    }
    table
});

#[inline]
fn entity_class(entity_type: EntityType) -> EntityClass {
    ENTITY_CLASSES
        .get(usize::from(entity_type.id))
        .copied()
        .unwrap_or_else(|| EntityClass::classify(entity_type))
}

#[derive(Default)]
pub(super) struct Tracker {
    viewers: Mutex<Viewers>,
    viewer_count: AtomicUsize,
    metadata: Mutex<HashMap<u8, Vec<u8>>>,
}

impl Entity {
    pub(crate) fn tracked_by(&self, p: &Player) -> bool {
        if self.tracker.viewer_count.load(Ordering::Acquire) == 0 {
            return false;
        }
        self.tracker
            .viewers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .binary_search_by_key(&p.client.id, |&(id, _)| id)
            .is_ok()
    }

    pub(crate) fn forget_viewer(&self, id: usize) {
        if self.tracker.viewer_count.load(Ordering::Acquire) == 0 {
            return;
        }
        let mut viewers = self
            .tracker
            .viewers
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Ok(idx) = viewers.binary_search_by_key(&id, |&(k, _)| k) {
            viewers.remove(idx);
            self.tracker
                .viewer_count
                .store(viewers.len(), Ordering::Release);
        }
    }

    #[inline]
    pub(crate) fn tracking_distance_with(&self, cfg: &EntityTrackingRange) -> i32 {
        entity_class(self.entity_type).tracking_distance(cfg)
    }

    pub(super) fn remember(&self, buf: &[u8]) {
        if self.entity_type != EntityType::PLAYER && !buf.is_empty() {
            let mut metadata = self
                .tracker
                .metadata
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            match metadata.get_mut(&buf[0]) {
                Some(existing) => {
                    if existing.as_slice() != buf {
                        existing.clear();
                        existing.extend_from_slice(buf);
                    }
                }
                None => {
                    metadata.insert(buf[0], buf.to_vec());
                }
            }
        }
    }

    #[inline]
    pub(crate) fn has_viewers(&self) -> bool {
        self.tracker.viewer_count.load(Ordering::Acquire) != 0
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
        if self.tracker.viewer_count.load(Ordering::Acquire) == 0 {
            return;
        }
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
            for (_, weak) in viewers.iter() {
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
        if inline_len == 1 && overflow.is_empty() {
            if let Some(p) = inline[0].take() {
                p.client.enqueue_packet_data(data).await;
            }
            return;
        }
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
        let viewers = {
            let mut guard = self
                .tracker
                .viewers
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            self.tracker.viewer_count.store(0, Ordering::Release);
            std::mem::take(&mut *guard)
        };
        if viewers.is_empty() {
            return;
        }
        let mut raw = Vec::with_capacity(16);
        let ids = [self.entity_id.into()];
        let packet = CRemoveEntities::new(&ids);
        if let Err(e) = packet.write(&mut raw) {
            log::error!("Failed to serialize CRemoveEntities: {e}");
            return;
        }
        let data = Bytes::from(raw);
        for (_, weak) in viewers {
            if let Some(p) = weak.upgrade() {
                p.client.enqueue_packet_data(data.clone()).await;
            }
        }
    }
}

#[derive(Clone, Copy)]
struct PlayerSnap {
    client_id: usize,
    player_idx: usize,
    pos: Vector3<f64>,
    watched: Cylindrical,
    camera: Option<(Uuid, i32)>,
    riding: i32,
    loaded: bool,
    closed: bool,
}

impl PlayerSnap {
    #[inline]
    fn from_player(p: &Player, player_idx: usize) -> Self {
        Self {
            client_id: p.client.id,
            player_idx,
            pos: p.position(),
            watched: p.watched_section.load(),
            camera: p.camera.load(),
            riding: p.riding.load(Ordering::Relaxed),
            loaded: p.has_client_loaded(),
            closed: p.client.closed.load(Ordering::Relaxed),
        }
    }

    #[inline]
    fn visible_at(
        &self,
        e: &Entity,
        pos: Vector3<f64>,
        chunk_x: i32,
        chunk_z: i32,
        distance: f64,
        enabled: bool,
    ) -> bool {
        if !enabled
            || self.camera == Some((e.entity_uuid, e.entity_id))
            || self.riding == e.entity_id
        {
            return true;
        }
        (self.pos.x - pos.x).abs() <= distance
            && (self.pos.z - pos.z).abs() <= distance
            && self.watched.is_within_distance(chunk_x, chunk_z)
    }
}

#[inline]
pub(crate) fn visible_at_chunk(
    e: &Entity,
    p: &Player,
    pos: Vector3<f64>,
    chunk_x: i32,
    chunk_z: i32,
    distance: f64,
    enabled: bool,
) -> bool {
    if !enabled
        || p.camera.load() == Some((e.entity_uuid, e.entity_id))
        || p.riding.load(Ordering::Relaxed) == e.entity_id
    {
        return true;
    }
    let here = p.position();
    let area = p.watched_section.load();
    (here.x - pos.x).abs() <= distance
        && (here.z - pos.z).abs() <= distance
        && area.is_within_distance(chunk_x, chunk_z)
}

#[inline]
fn visible(e: &Entity, p: &Player, tracked: bool) -> bool {
    let cfg = &advanced_config().entity_tracking_range;
    let pos = e.pos.load();
    let chunk_x = pos.x.floor() as i32 >> 4;
    let chunk_z = pos.z.floor() as i32 >> 4;
    let distance = f64::from(e.tracking_distance_with(cfg))
        + if tracked {
            f64::from(cfg.hysteresis)
        } else {
            0.0
        };
    visible_at_chunk(e, p, pos, chunk_x, chunk_z, distance, cfg.enabled)
}

pub(crate) struct JoinVisibility {
    snap: PlayerSnap,
    cfg: &'static EntityTrackingRange,
}

impl JoinVisibility {
    pub(crate) fn new(p: &Player) -> Self {
        Self {
            snap: PlayerSnap::from_player(p, 0),
            cfg: &advanced_config().entity_tracking_range,
        }
    }

    #[inline]
    pub(crate) fn visible(&self, e: &Entity) -> bool {
        let pos = e.pos.load();
        let chunk_x = pos.x.floor() as i32 >> 4;
        let chunk_z = pos.z.floor() as i32 >> 4;
        let distance = f64::from(e.tracking_distance_with(self.cfg));
        self.snap
            .visible_at(e, pos, chunk_x, chunk_z, distance, self.cfg.enabled)
    }
}

pub(crate) async fn watch(t: &dyn EntityBase, p: &Arc<Player>, replay: bool) {
    let e = t.get_entity();
    if !visible(e, p, false) {
        return;
    }
    {
        let mut viewers = e.tracker.viewers.lock().unwrap_or_else(|e| e.into_inner());
        match viewers.binary_search_by_key(&p.client.id, |&(id, _)| id) {
            Ok(idx) => {
                if std::ptr::eq(viewers[idx].1.as_ptr(), Arc::as_ptr(p)) {
                    return;
                }
                viewers[idx].1 = Arc::downgrade(p);
            }
            Err(idx) => {
                viewers.insert(idx, (p.client.id, Arc::downgrade(p)));
                e.tracker
                    .viewer_count
                    .store(viewers.len(), Ordering::Release);
            }
        }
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
    let buf = {
        let metadata = e.tracker.metadata.lock().unwrap_or_else(|e| e.into_inner());
        if metadata.is_empty() {
            Vec::new()
        } else {
            let total: usize = metadata.values().map(Vec::len).sum();
            let mut buf = Vec::with_capacity(total + 1);
            for entry in metadata.values() {
                buf.extend_from_slice(entry);
            }
            buf.push(255);
            buf
        }
    };
    if !buf.is_empty() {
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

/// Reusable scratch buffers for `World::refresh_viewers`. Taken out of the
/// mutex before any await and cleared of player `Arc`s on drop.
#[derive(Default)]
pub(crate) struct TrackerScratch {
    snaps: Vec<PlayerSnap>,
    loaded_snaps: Vec<usize>,
    special_snaps: Vec<usize>,
    grid_items: Vec<((i32, i32), usize)>,
    grid_spans: HashMap<(i32, i32), (usize, usize)>,
    known_ids: Vec<usize>,
    gone: HashMap<usize, (Arc<Player>, Vec<VarInt>)>,
}

impl TrackerScratch {
    fn clear_refs(&mut self) {
        self.gone.clear();
    }
}

struct ScratchGuard<'a, T: Default> {
    slot: &'a Mutex<T>,
    value: Option<T>,
    on_drop: fn(&mut T),
}

impl<'a, T: Default> ScratchGuard<'a, T> {
    fn take(slot: &'a Mutex<T>, on_drop: fn(&mut T)) -> Self {
        let value = std::mem::take(&mut *slot.lock().unwrap_or_else(|e| e.into_inner()));
        Self {
            slot,
            value: Some(value),
            on_drop,
        }
    }

    fn get_mut(&mut self) -> &mut T {
        self.value.as_mut().expect("scratch present until drop")
    }
}

impl<T: Default> Drop for ScratchGuard<'_, T> {
    fn drop(&mut self) {
        if let Some(mut value) = self.value.take() {
            (self.on_drop)(&mut value);
            *self.slot.lock().unwrap_or_else(|e| e.into_inner()) = value;
        }
    }
}

#[inline]
fn contains_sorted(ids: &[usize], id: usize) -> bool {
    if ids.len() <= 8 {
        ids.contains(&id)
    } else {
        ids.binary_search(&id).is_ok()
    }
}

impl World {
    pub(crate) async fn refresh_viewers(
        &self,
        entities: &[Arc<dyn EntityBase>],
        active_players: &[Arc<Player>],
    ) {
        let mut guard = ScratchGuard::take(&self.tracker_scratch, TrackerScratch::clear_refs);
        let scratch = guard.get_mut();
        scratch.snaps.clear();
        scratch.loaded_snaps.clear();
        scratch.special_snaps.clear();
        scratch.grid_items.clear();
        scratch.grid_spans.clear();
        scratch.gone.clear();

        for (idx, p) in active_players.iter().enumerate() {
            scratch.snaps.push(PlayerSnap::from_player(p, idx));
        }
        scratch.snaps.sort_unstable_by_key(|s| s.client_id);
        for (snap_idx, snap) in scratch.snaps.iter().enumerate() {
            if snap.loaded && !snap.closed {
                scratch.loaded_snaps.push(snap_idx);
                if snap.camera.is_some() || snap.riding >= 0 {
                    scratch.special_snaps.push(snap_idx);
                }
            }
        }

        let cfg = &advanced_config().entity_tracking_range;
        let loaded_count = scratch.loaded_snaps.len();
        let use_grid = cfg.enabled && loaded_count >= 8;
        if use_grid {
            for &snap_idx in &scratch.loaded_snaps {
                let pos = scratch.snaps[snap_idx].pos;
                scratch
                    .grid_items
                    .push(((cell(pos.x), cell(pos.z)), snap_idx));
            }
            scratch.grid_items.sort_unstable_by_key(|&(c, _)| c);
            let mut i = 0;
            while i < scratch.grid_items.len() {
                let c = scratch.grid_items[i].0;
                let mut end = i + 1;
                while end < scratch.grid_items.len() && scratch.grid_items[end].0 == c {
                    end += 1;
                }
                scratch.grid_spans.insert(c, (i, end));
                i = end;
            }
        }

        for target in entities {
            let e = target.get_entity();
            let had_viewers = e.tracker.viewer_count.load(Ordering::Acquire) != 0;
            if !had_viewers && loaded_count == 0 {
                continue;
            }
            let base_dist = e.tracking_distance_with(cfg);
            let pos = e.pos.load();
            let chunk_x = pos.x.floor() as i32 >> 4;
            let chunk_z = pos.z.floor() as i32 >> 4;
            let exit_dist = f64::from(base_dist) + f64::from(cfg.hysteresis);
            scratch.known_ids.clear();

            if had_viewers {
                let mut viewers = e.tracker.viewers.lock().unwrap_or_else(|e| e.into_inner());
                viewers.retain(|&(id, ref weak)| {
                    if let Ok(snap_idx) = scratch.snaps.binary_search_by_key(&id, |s| s.client_id) {
                        let snap = scratch.snaps[snap_idx];
                        let player = &active_players[snap.player_idx];
                        if std::ptr::eq(weak.as_ptr(), Arc::as_ptr(player)) {
                            if snap.closed {
                                return false;
                            }
                            if snap.visible_at(e, pos, chunk_x, chunk_z, exit_dist, cfg.enabled) {
                                scratch.known_ids.push(id);
                                return true;
                            }
                            scratch
                                .gone
                                .entry(id)
                                .or_insert_with(|| (player.clone(), Vec::new()))
                                .1
                                .push(e.entity_id.into());
                            return false;
                        }
                    }
                    let Some(p) = weak.upgrade() else {
                        return false;
                    };
                    if p.client.closed.load(Ordering::Relaxed) {
                        return false;
                    }
                    if visible_at_chunk(e, &p, pos, chunk_x, chunk_z, exit_dist, cfg.enabled) {
                        scratch.known_ids.push(id);
                        true
                    } else {
                        scratch
                            .gone
                            .entry(id)
                            .or_insert_with(|| (p, Vec::new()))
                            .1
                            .push(e.entity_id.into());
                        false
                    }
                });
                e.tracker
                    .viewer_count
                    .store(viewers.len(), Ordering::Release);
            }

            if loaded_count == 0 {
                continue;
            }
            let enter_dist = f64::from(base_dist);
            let (x0, x1) = (cell(pos.x - enter_dist), cell(pos.x + enter_dist));
            let (z0, z1) = (cell(pos.z - enter_dist), cell(pos.z + enter_dist));
            let cells = (i64::from(x1) - i64::from(x0) + 1) * (i64::from(z1) - i64::from(z0) + 1);
            if use_grid && x0 <= x1 && z0 <= z1 && cells <= loaded_count as i64 {
                for x in x0..=x1 {
                    for z in z0..=z1 {
                        if let Some(&(start, end)) = scratch.grid_spans.get(&(x, z)) {
                            for &(_, snap_idx) in &scratch.grid_items[start..end] {
                                let snap = scratch.snaps[snap_idx];
                                if !contains_sorted(&scratch.known_ids, snap.client_id)
                                    && snap.visible_at(
                                        e,
                                        pos,
                                        chunk_x,
                                        chunk_z,
                                        enter_dist,
                                        cfg.enabled,
                                    )
                                {
                                    watch(target.as_ref(), &active_players[snap.player_idx], true)
                                        .await;
                                }
                            }
                        }
                    }
                }
                for &snap_idx in &scratch.special_snaps {
                    let snap = scratch.snaps[snap_idx];
                    if (snap.camera == Some((e.entity_uuid, e.entity_id))
                        || snap.riding == e.entity_id)
                        && !contains_sorted(&scratch.known_ids, snap.client_id)
                    {
                        watch(target.as_ref(), &active_players[snap.player_idx], true).await;
                    }
                }
            } else {
                for &snap_idx in &scratch.loaded_snaps {
                    let snap = scratch.snaps[snap_idx];
                    if !contains_sorted(&scratch.known_ids, snap.client_id)
                        && snap.visible_at(e, pos, chunk_x, chunk_z, enter_dist, cfg.enabled)
                    {
                        watch(target.as_ref(), &active_players[snap.player_idx], true).await;
                    }
                }
            }
        }

        for (_, (p, ids)) in scratch.gone.drain() {
            p.client.enqueue_packet(&CRemoveEntities::new(&ids)).await;
        }
    }
}

/// Index only the existing tick snapshot. Live player interactions still read
/// current positions. Small populations and broad ranges use a linear scan.
#[derive(Default)]
pub(crate) struct ActivationPlayers {
    positions: Vec<Vector3<f64>>,
    grid_items: Vec<((i32, i32), usize)>,
    grid_spans: HashMap<(i32, i32), (usize, usize)>,
}

fn cell(v: f64) -> i32 {
    (v.floor() as i32) >> 6
}

impl ActivationPlayers {
    pub(crate) fn new(positions: Vec<Vector3<f64>>) -> Self {
        let mut this = Self::default();
        this.reset_with(&positions);
        this
    }

    pub(crate) fn reset_with(&mut self, positions: &[Vector3<f64>]) {
        self.positions.clear();
        self.positions.extend_from_slice(positions);
        self.grid_items.clear();
        self.grid_spans.clear();
        let ranges = &advanced_config().entity_activation_range;
        if self.positions.len() >= 32 && (ranges.animals != 0 || ranges.monsters != 0) {
            for (i, p) in self.positions.iter().enumerate() {
                self.grid_items.push(((cell(p.x), cell(p.z)), i));
            }
            self.grid_items.sort_unstable_by_key(|&(c, _)| c);
            let mut i = 0;
            while i < self.grid_items.len() {
                let c = self.grid_items[i].0;
                let mut end = i + 1;
                while end < self.grid_items.len() && self.grid_items[end].0 == c {
                    end += 1;
                }
                self.grid_spans.insert(c, (i, end));
                i = end;
            }
        }
    }

    fn within(&self, pos: Vector3<f64>, range: f64) -> bool {
        let range_sq = range * range;
        let close = |p: &Vector3<f64>| p.squared_distance_to_vec(pos) <= range_sq;
        if !self.grid_spans.is_empty() {
            let (x0, x1) = (cell(pos.x - range), cell(pos.x + range));
            let (z0, z1) = (cell(pos.z - range), cell(pos.z + range));
            let cells = (i64::from(x1) - i64::from(x0) + 1) * (i64::from(z1) - i64::from(z0) + 1);
            if cells <= 16 {
                for x in x0..=x1 {
                    for z in z0..=z1 {
                        if let Some(&(start, end)) = self.grid_spans.get(&(x, z))
                            && self.grid_items[start..end]
                                .iter()
                                .any(|&(_, i)| close(&self.positions[i]))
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

pub(crate) struct ActivationGuard<'a>(ScratchGuard<'a, ActivationPlayers>);

impl<'a> ActivationGuard<'a> {
    pub(crate) fn take(slot: &'a Mutex<ActivationPlayers>, positions: &[Vector3<f64>]) -> Self {
        let mut guard = ScratchGuard::take(slot, |_| {});
        guard.get_mut().reset_with(positions);
        Self(guard)
    }

    #[inline]
    pub(crate) fn players(&self) -> &ActivationPlayers {
        self.0
            .value
            .as_ref()
            .expect("activation scratch present until drop")
    }
}

pub(crate) fn active(t: &dyn EntityBase, tick: i64, player_positions: &ActivationPlayers) -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    let Some(m) = t.mob() else {
        return true;
    };
    let e = t.get_entity();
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
    let (range, every, duration) = match entity_class(e.entity_type).activation {
        ActivationKind::Animal => (a.animals, w.animals_every, w.animals_for),
        ActivationKind::Monster => (a.monsters, w.monsters_every, w.monsters_for),
        ActivationKind::Always => return true,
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
