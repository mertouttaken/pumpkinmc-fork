use super::Goal;
use crate::{
    entity::{EntityBase, ai::path::NavigatorGoal, mob::MobEntity, player::Player},
    world::World,
};
use async_trait::async_trait;
use pumpkin_data::damage::DamageType;
use pumpkin_protocol::client::play::{Animation, CEntityAnimation, CEntityVelocity};
use pumpkin_util::{
    Difficulty, GameMode,
    math::{boundingbox::BoundingBox, position::BlockPos, vector2::Vector2, vector3::Vector3},
};
use pumpkin_world::{block::registry::collision_shapes, chunk::ChunkData};
use std::sync::atomic::{AtomicU8, Ordering};
use tokio::sync::OwnedRwLockReadGuard;

use pumpkin_data::{
    entity::{EffectType, EntityPose, EntityType},
    sound::Sound,
};
use pumpkin_protocol::client::play::{EquipmentSlot, MetaDataType, Metadata};
use pumpkin_protocol::codec::var_int::VarInt;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

#[derive(Default)]
struct Focus {
    id: Option<uuid::Uuid>,
    lost: u8,
    ticks: u32,
    last_seen: Option<Vector3<f64>>,
    warden_anger: std::collections::HashMap<uuid::Uuid, u8>,
    warden_last_pos: std::collections::HashMap<uuid::Uuid, Vector3<f64>>,
    warden_investigate: Option<Vector3<f64>>,
    warden_charge: u8,
    warden_recovery: u8,
    warden_last_hit: Option<(i32, u32)>,
    warden_listen: u8,
    warden_search: u8,
    warden_display: u8,
    warden_sniff_cd: u16,
    warden_sniff_ticks: u8,
    warden_idle_ticks: u16,
    warden_dig_ticks: u8,
    warden_mob_target: Option<uuid::Uuid>,
    warden_mob_last_pos: std::collections::HashMap<uuid::Uuid, Vector3<f64>>,
}

pub struct TargetGoal {
    focus: tokio::sync::Mutex<Focus>,
    cooldown: AtomicU8,
    range: f64,
}

impl TargetGoal {
    pub fn range_for(name: &str) -> Option<f64> {
        Some(match name {
            "ender_dragon" => 128.,
            "wither" => 70.,
            "enderman" | "ghast" => 64.,
            "zombie" | "husk" | "zombie_villager" | "drowned" => 35.,
            "skeleton" | "stray" | "bogged" | "pillager" | "vindicator" | "ravager"
            | "piglin_brute" | "blaze" | "warden" | "evoker" => 32.,
            "witch" => 24.,
            "creeper" | "spider" | "cave_spider" | "wither_skeleton" | "silverfish"
            | "endermite" | "zoglin" | "hoglin" | "vex" | "guardian" | "elder_guardian"
            | "slime" | "magma_cube" => 16.,
            _ => return None,
        })
    }
    #[must_use]
    pub fn new(range: f64) -> Self {
        Self {
            focus: Default::default(),
            cooldown: AtomicU8::new(0),
            range,
        }
    }
}

async fn player_staring_at_enderman(player: &Player, enderman_eye: Vector3<f64>) -> bool {
    // Wearing a carved pumpkin protects from Enderman gaze aggro.
    let wearing_pumpkin = {
        let inv = player.inventory.lock().await;
        inv.armor_slots()[0]
            .as_ref()
            .is_some_and(|s| s.item.id == pumpkin_data::item::Item::CARVED_PUMPKIN.id)
    };
    if wearing_pumpkin {
        return false;
    }
    let pe = player.get_entity();
    let p_eye = player
        .position()
        .add_raw(0.0, f64::from(pe.standing_eye_height), 0.0);
    let to_enderman = enderman_eye.sub(&p_eye);
    let dist = to_enderman.length();
    if dist < 0.5 || dist > 64.0 {
        return false;
    }
    let yaw = f64::from(pe.yaw.load()).to_radians();
    let pitch = f64::from(pe.pitch.load()).to_radians();
    let look = Vector3::new(
        -yaw.sin() * pitch.cos(),
        -pitch.sin(),
        yaw.cos() * pitch.cos(),
    );
    let dir = to_enderman.multiply(1.0 / dist, 1.0 / dist, 1.0 / dist);
    let dot = look.x * dir.x + look.y * dir.y + look.z * dir.z;
    dot > 1.0 - (0.025 / dist)
}

fn world_difficulty(world: &World) -> Difficulty {
    match world.difficulty.load(Relaxed) {
        0 => Difficulty::Peaceful,
        1 => Difficulty::Easy,
        2 => Difficulty::Normal,
        _ => Difficulty::Hard,
    }
}

pub(crate) fn scaled_damage(base: f32, difficulty: &Difficulty) -> f32 {
    match difficulty {
        Difficulty::Peaceful => 0.0,
        Difficulty::Easy => (base * 0.5 + 1.).min(base),
        Difficulty::Normal => base,
        Difficulty::Hard => base * 1.5,
    }
}

fn eligible(p: &Player) -> bool {
    p.has_client_loaded()
        && matches!(p.gamemode.load(), GameMode::Survival | GameMode::Adventure)
        && p.living_entity.health.load() > 0.0
        && !p
            .living_entity
            .entity
            .is_invulnerable_to(&DamageType::MOB_ATTACK)
}

// Clip the eye-to-eye segment against each collision box, including thin blocks.
fn intersects(a: Vector3<f64>, b: Vector3<f64>, bounds: &BoundingBox) -> bool {
    segment_entry(a, b, bounds).is_some()
}

pub(crate) fn segment_entry(a: Vector3<f64>, b: Vector3<f64>, bounds: &BoundingBox) -> Option<f64> {
    let (mut near, mut far) = (0.0_f64, 1.0_f64);
    for (start, end, min, max) in [
        (a.x, b.x, bounds.min.x, bounds.max.x),
        (a.y, b.y, bounds.min.y, bounds.max.y),
        (a.z, b.z, bounds.min.z, bounds.max.z),
    ] {
        let delta = end - start;
        if delta.abs() < 1e-10 {
            if start < min || start > max {
                return None;
            }
            continue;
        }
        let t = (min - start) / delta;
        let u = (max - start) / delta;
        near = near.max(t.min(u));
        far = far.min(t.max(u));
        if near > far {
            return None;
        }
    }
    Some(near)
}

pub(crate) async fn visible(world: &World, a: Vector3<f64>, b: Vector3<f64>) -> bool {
    clear_segment(world, a, b, false).await
}

async fn clear_segment(world: &World, a: Vector3<f64>, b: Vector3<f64>, vibration: bool) -> bool {
    use pumpkin_data::tag::Tagable;
    // Traverse only voxels crossed by the sight line. Include fences below each voxel.
    let d = b.sub(&a);
    let mut cell = [a.x.floor() as i32, a.y.floor() as i32, a.z.floor() as i32];
    let mut step = [0; 3];
    let mut edge = [f64::INFINITY; 3];
    let mut interval = edge;
    for (i, (start, delta)) in [(a.x, d.x), (a.y, d.y), (a.z, d.z)].into_iter().enumerate() {
        if delta.abs() < 1e-10 {
            continue;
        }
        step[i] = if delta > 0. { 1 } else { -1 };
        edge[i] = (f64::from(cell[i] + step[i].max(0)) - start) / delta;
        interval[i] = 1. / delta.abs();
    }
    let mut cached: Option<(Vector2<i32>, OwnedRwLockReadGuard<ChunkData>)> = None;
    loop {
        if cell[1] >= -64 {
            let key = Vector2::new(cell[0].div_euclid(16), cell[2].div_euclid(16));
            let rx = cell[0].rem_euclid(16) as usize;
            let rz = cell[2].rem_euclid(16) as usize;
            if cached.as_ref().is_none_or(|(k, _)| *k != key) {
                // Drop previous chunk lock before awaiting the next chunk.
                drop(cached.take());
                let Some(chunk) = world.level.try_get_chunk(key).map(|c| c.value().clone()) else {
                    return false;
                };
                cached = Some((key, chunk.read_owned().await));
            }
            let Some((_, guard)) = cached.as_ref() else {
                unreachable!();
            };
            for y in [cell[1], cell[1] - 1] {
                if y < -64 || (vibration && y != cell[1]) {
                    continue;
                }
                let state = crate::entity::ai::path::chunk_block_at(guard, rx, y, rz);
                if state == 0 {
                    continue;
                }
                if vibration {
                    if pumpkin_data::block::Block::from_state_id(state).is_some_and(|b| {
                        b.is_tagged_with("minecraft:occludes_vibration_signals") == Some(true)
                    }) {
                        return false;
                    }
                    continue;
                }
                let pos = BlockPos::new(cell[0], y, cell[2]);
                let base = BoundingBox::from_block_raw(&pos);
                for shape in collision_shapes(state).unwrap_or_default().iter() {
                    if intersects(
                        a,
                        b,
                        &base.offset(BoundingBox::new_array(shape.min, shape.max)),
                    ) {
                        return false;
                    }
                }
            }
        }
        let mut axis = 0;
        for i in 1..3 {
            if edge[i] < edge[axis] {
                axis = i;
            }
        }
        if edge[axis] > 1. {
            break;
        }
        cell[axis] += step[axis];
        edge[axis] += interval[axis];
    }
    true
}

async fn vibration_reaches(world: &World, eye: Vector3<f64>, at: Vector3<f64>) -> bool {
    use pumpkin_data::tag::Tagable;
    let feet = BlockPos::new(
        at.x.floor() as i32,
        (at.y - 0.01).floor() as i32,
        at.z.floor() as i32,
    );
    let Some(floor) = crate::entity::ai::path::loaded_state(world, feet)
        .await
        .and_then(pumpkin_data::block::Block::from_state_id)
    else {
        return false;
    };
    floor.is_tagged_with("minecraft:dampens_vibrations") != Some(true)
        && clear_segment(world, eye, at.add_raw(0., 0.1, 0.), true).await
}

#[async_trait]
impl Goal for TargetGoal {
    async fn can_start(&self, mob: &MobEntity) -> bool {
        let e = mob.get_entity();
        if e.entity_type.resource_name == "warden"
            && !pumpkin_config::advanced_config().mob_ai.warden_ai_enabled
        {
            return false;
        }
        let world = e.world.read().await.clone();
        world_difficulty(&world) != Difficulty::Peaceful
    }
    async fn should_continue(&self, mob: &MobEntity) -> bool {
        if self.can_start(mob).await {
            return true;
        }
        let previous = std::mem::take(&mut *self.focus.lock().await);
        if previous.warden_display != 0 {
            mob.get_entity()
                .send_meta_data(&[Metadata::new(16, MetaDataType::Integer, VarInt(0))])
                .await;
        }
        if previous.warden_sniff_ticks > 0 || previous.warden_dig_ticks > 0 {
            mob.get_entity().set_pose(EntityPose::Standing).await;
        }
        mob.navigator.lock().await.cancel();
        if mob.fuse.swap(0, Relaxed) > 0 && mob.get_entity().entity_type == EntityType::CREEPER {
            mob.get_entity()
                .send_meta_data(&[Metadata::new(16, MetaDataType::Integer, VarInt(-1))])
                .await;
        }
        false
    }
    async fn tick(&self, mob: &MobEntity) {
        let wait = self.cooldown.load(Ordering::Relaxed);
        self.cooldown
            .store(wait.saturating_sub(1), Ordering::Relaxed);
        let attacker = mob.get_entity();
        let pos = attacker.pos.load();
        let world = attacker.world.read().await.clone();
        let diff = world_difficulty(&world);
        let name = attacker.entity_type.resource_name;
        let ai_cfg = &pumpkin_config::advanced_config().mob_ai;
        if (!ai_cfg.boss_ai_enabled && matches!(name, "ender_dragon" | "wither" | "warden"))
            || (name == "warden" && !ai_cfg.warden_ai_enabled)
        {
            return;
        }
        let ranged = matches!(
            name,
            "skeleton" | "stray" | "bogged" | "pillager" | "blaze" | "ghast" | "wither"
        );
        let mut focus = self.focus.lock().await;
        if focus.ticks == 0 && matches!(name, "skeleton" | "stray" | "bogged" | "pillager") {
            use pumpkin_data::item::Item;
            mob.living_entity
                .send_equipment_changes(&[(
                    EquipmentSlot::MainHand,
                    pumpkin_world::item::ItemStack::new(
                        1,
                        if name == "pillager" {
                            Item::CROSSBOW
                        } else {
                            Item::BOW
                        },
                    ),
                )])
                .await;
        }
        focus.ticks = focus.ticks.wrapping_add(1);
        // These abilities must run before the idle target-acquisition throttle.
        if name == "wither" && focus.ticks % 20 == 0 {
            let max = attacker.entity_type.max_health.unwrap_or(300.);
            let hp = mob.living_entity.health.load();
            if hp > 0. && hp < max {
                mob.living_entity.set_health((hp + 1.).min(max)).await;
            }
        }
        if name == "witch" && focus.ticks % 50 == 0 {
            let hp = mob.living_entity.health.load();
            if hp > 0. && hp < 13. {
                mob.living_entity.set_health((hp + 6.).min(26.)).await;
                attacker.play_sound(Sound::EntityWitchDrink).await;
            }
        }
        if name == "enderman"
            && ai_cfg.enderman_teleport
            && focus.ticks % 10 == 1
            && crate::entity::ai::path::loaded_state(&world, attacker.block_pos.load())
                .await
                .and_then(pumpkin_data::block::Block::from_state_id)
                .is_some_and(|b| b.name == "water")
        {
            teleport_enderman(&world, attacker, pos).await;
            return;
        }
        if name == "warden" {
            focus.warden_recovery = focus.warden_recovery.saturating_sub(1);
            focus.warden_listen = focus.warden_listen.saturating_sub(1);
            focus.warden_search = focus.warden_search.saturating_sub(1);
            focus.warden_sniff_cd = focus.warden_sniff_cd.saturating_sub(1);
            if focus.warden_search == 0
                && focus.warden_investigate.take().is_some()
                && focus.id.is_none()
                && focus.warden_mob_target.is_none()
            {
                mob.navigator.lock().await.cancel();
            }
            if focus.ticks % 120 == 1 {
                for nearby in world.nearby_player_list(pos, 20.).await {
                    if eligible(&nearby) && !nearby.abilities.lock().await.invulnerable {
                        nearby
                            .receive_effect(EffectType::Darkness, 260, 0, 1.)
                            .await;
                    }
                }
            }
            // Active burrowing countdown (aborted if any anger/vibration/hit arrives).
            if focus.warden_dig_ticks > 0 {
                if !focus.warden_anger.is_empty()
                    || focus.warden_investigate.is_some()
                    || mob.living_entity.player_hit_ticks.load(Relaxed) > 0
                {
                    focus.warden_dig_ticks = 0;
                    focus.warden_idle_ticks = 0;
                    attacker.set_pose(EntityPose::Standing).await;
                } else {
                    focus.warden_dig_ticks -= 1;
                    if focus.warden_dig_ticks == 0 {
                        attacker.remove().await;
                    }
                    return;
                }
            }
            // Active sniffing countdown: scent-detect closest living target within 6H x 20V.
            if focus.warden_sniff_ticks > 0 {
                focus.warden_sniff_ticks -= 1;
                if focus.warden_sniff_ticks == 0 {
                    attacker.set_pose(EntityPose::Standing).await;
                    let mut best: Option<(uuid::Uuid, Vector3<f64>, f64)> = None;
                    for p in world.nearby_player_list(pos, 24.).await {
                        if !eligible(&p) || p.abilities.lock().await.invulnerable {
                            continue;
                        }
                        let at = p.position();
                        let dx = pos.x - at.x;
                        let dy = pos.y - at.y;
                        let dz = pos.z - at.z;
                        let dx2 = dx * dx;
                        let dz2 = dz * dz;
                        if dx2 + dz2 <= 36. && dy.abs() <= 20. {
                            let d = dx2 + dy * dy + dz2;
                            if best.is_none_or(|(_, _, bd)| d < bd) {
                                best = Some((p.gameprofile.id, at, d));
                            }
                        }
                    }
                    if best.is_none() {
                        let entities = world.entities.read().await;
                        for ent in entities.values() {
                            let ee = ent.get_entity();
                            if ee.entity_uuid == attacker.entity_uuid
                                || !warden_living_target(ee.entity_type.resource_name)
                            {
                                continue;
                            }
                            if !ent
                                .get_living_entity()
                                .is_some_and(|l| l.health.load() > 0.)
                            {
                                continue;
                            }
                            let at = ee.pos.load();
                            let dx = pos.x - at.x;
                            let dy = pos.y - at.y;
                            let dz = pos.z - at.z;
                            let dx2 = dx * dx;
                            let dz2 = dz * dz;
                            if dx2 + dz2 <= 36. && dy.abs() <= 20. {
                                let d = dx2 + dy * dy + dz2;
                                if best.is_none_or(|(_, _, bd)| d < bd) {
                                    best = Some((ee.entity_uuid, at, d));
                                }
                            }
                        }
                    }
                    if let Some((uid, at, _)) = best {
                        let entry = focus.warden_anger.entry(uid).or_insert(0);
                        let was_angry = *entry >= 80;
                        *entry = entry.saturating_add(35).min(150);
                        let anger = *entry;
                        focus.warden_investigate = Some(at);
                        focus.warden_search = 100;
                        focus.warden_idle_ticks = 0;
                        if !was_angry && anger >= 80 {
                            attacker.play_sound(Sound::EntityWardenRoar).await;
                        }
                    }
                }
            }
            // Track calm idle ticks for natural burrowing (60s = 1200 ticks, persistent/named exempt).
            if focus.id.is_none()
                && focus.warden_mob_target.is_none()
                && focus.warden_anger.is_empty()
                && focus.warden_investigate.is_none()
                && focus.warden_sniff_ticks == 0
                && !attacker.persistent.load(Relaxed)
                && attacker.custom_name_clone().is_none()
            {
                focus.warden_idle_ticks = focus.warden_idle_ticks.saturating_add(1);
                if focus.warden_idle_ticks >= 1200 {
                    focus.warden_dig_ticks = 100;
                    focus.warden_idle_ticks = 0;
                    mob.navigator.lock().await.cancel();
                    attacker.set_pose(EntityPose::Digging).await;
                    attacker.play_sound(Sound::EntityWardenDig).await;
                    return;
                }
            } else {
                focus.warden_idle_ticks = 0;
            }
        }
        // Idle acquisition runs on ticks 1, 11, ... . Decay must also run on tick 20.
        if name == "warden" && focus.ticks % 20 == 0 {
            focus.warden_anger.retain(|_, v| {
                *v = v.saturating_sub(1);
                *v > 0
            });
        }
        if focus.id.is_none()
            && focus.warden_mob_target.is_none()
            && focus.ticks % 10 != 1
            && mob.fuse.load(Relaxed) == 0
        {
            return;
        }
        let nearby_players = world.nearby_player_list(pos, self.range).await;
        let candidates: Vec<(f64, Vector3<f64>, Arc<Player>)> = if name != "warden"
            && let Some(tracked_id) = focus.id
        {
            nearby_players
                .into_iter()
                .find(|p| p.gameprofile.id == tracked_id && eligible(p))
                .map(|p| {
                    let at = p.position();
                    (pos.squared_distance_to_vec(at), at, p)
                })
                .into_iter()
                .collect()
        } else {
            let mut list = Vec::new();
            for p in nearby_players.into_iter().filter(|p| eligible(p)) {
                let at = p.position();
                let distance = pos.squared_distance_to_vec(at);
                let retaliating = mob.living_entity.player_hit_ticks.load(Relaxed) > 0
                    && mob.living_entity.last_player_hit.load() == Some(p.entity_id());
                if name != "warden" && !retaliating {
                    let entity = p.get_entity();
                    let mut range = self.range;
                    if entity.sneaking.load(Relaxed) {
                        range *= 0.8;
                    }
                    if entity.invisible() {
                        let armor = p
                            .inventory
                            .lock()
                            .await
                            .armor_slots()
                            .iter()
                            .filter(|item| item.is_some())
                            .count();
                        range *= 0.7 * (armor as f64 / 4.0).max(0.1);
                    }
                    if distance > range.max(2.).powi(2) {
                        continue;
                    }
                }
                list.push((distance, at, p));
            }
            list.sort_by(|a, b| a.0.total_cmp(&b.0));
            list
        };
        let eye = pos.add_raw(0., f64::from(attacker.standing_eye_height), 0.);

        let provoked_by = |p: &Player| {
            mob.living_entity.player_hit_ticks.load(Relaxed) > 0
                && mob.living_entity.last_player_hit.load() == Some(p.entity_id())
        };
        if name == "warden" {
            let remaining = u32::from(mob.living_entity.player_hit_ticks.load(Relaxed));
            let hit = mob
                .living_entity
                .last_player_hit
                .load()
                .filter(|_| remaining > 0);
            let fresh = hit.filter(|&id| {
                focus
                    .warden_last_hit
                    .is_none_or(|(old, t)| old != id || remaining > t)
            });
            focus.warden_last_hit = hit.map(|id| (id, remaining));
            let sample = focus.ticks % 10 == 1;
            if sample || fresh.is_some() {
                let mut positions = if sample {
                    std::collections::HashMap::with_capacity(candidates.len())
                } else {
                    std::collections::HashMap::new()
                };
                let mut heard = None;
                for &(d, at, ref p) in &candidates {
                    let pid = p.gameprofile.id;
                    let pe = p.get_entity();
                    if sample {
                        positions.insert(pid, at);
                    }
                    let struck = fresh == Some(p.entity_id());
                    let vibrated = sample
                        && focus.warden_listen == 0
                        && d <= 256.
                        && (d <= 2.25
                            || (!pe.sneaking.load(Relaxed)
                                && focus
                                    .warden_last_pos
                                    .get(&pid)
                                    .is_some_and(|old| old.squared_distance_to_vec(at) > 0.04)));
                    if (struck
                        || (vibrated
                            && heard.is_none()
                            && vibration_reaches(&world, eye, at).await))
                        && !p.abilities.lock().await.invulnerable
                    {
                        heard = Some((pid, at, struck));
                    }
                }
                if sample {
                    focus.warden_last_pos = positions;
                }
                if let Some((pid, at, struck)) = heard {
                    let entry = focus.warden_anger.entry(pid).or_insert(0);
                    let was_angry = *entry >= 80;
                    *entry = entry.saturating_add(if struck { 100 } else { 35 }).min(150);
                    let anger = *entry;
                    focus.warden_investigate = Some(at);
                    focus.warden_search = 100;
                    focus.warden_listen = 40;
                    focus.warden_idle_ticks = 0;
                    if focus.warden_sniff_ticks > 0 {
                        focus.warden_sniff_ticks = 0;
                        attacker.set_pose(EntityPose::Standing).await;
                    }
                    if !was_angry && anger >= 80 {
                        attacker.play_sound(Sound::EntityWardenRoar).await;
                    } else if anger >= 40 {
                        attacker.play_sound(Sound::EntityWardenListeningAngry).await;
                    } else {
                        attacker.play_sound(Sound::EntityWardenListening).await;
                    }
                } else if sample && focus.warden_listen == 0 {
                    // Sample nearby moving projectiles (distractions) and non-player living mobs.
                    let mut mob_positions = std::collections::HashMap::new();
                    let mut proj_candidate: Option<Vector3<f64>> = None;
                    let mut mob_candidate: Option<(uuid::Uuid, Vector3<f64>)> = None;
                    {
                        let entities = world.entities.read().await;
                        for ent in entities.values() {
                            let ee = ent.get_entity();
                            if ee.entity_uuid == attacker.entity_uuid {
                                continue;
                            }
                            let at = ee.pos.load();
                            let d = pos.squared_distance_to_vec(at);
                            if d > 256. {
                                continue;
                            }
                            let kind = ee.entity_type.resource_name;
                            if warden_projectile(kind) {
                                mob_positions.insert(ee.entity_uuid, at);
                                if proj_candidate.is_none()
                                    && focus
                                        .warden_mob_last_pos
                                        .get(&ee.entity_uuid)
                                        .is_none_or(|old| old.squared_distance_to_vec(at) > 0.02)
                                {
                                    proj_candidate = Some(at);
                                }
                            } else if warden_living_target(kind)
                                && ent
                                    .get_living_entity()
                                    .is_some_and(|l| l.health.load() > 0.)
                            {
                                mob_positions.insert(ee.entity_uuid, at);
                                if mob_candidate.is_none()
                                    && (d <= 2.25
                                        || focus
                                            .warden_mob_last_pos
                                            .get(&ee.entity_uuid)
                                            .is_some_and(|old| {
                                                old.squared_distance_to_vec(at) > 0.04
                                            }))
                                {
                                    mob_candidate = Some((ee.entity_uuid, at));
                                }
                            }
                        }
                    }
                    focus.warden_mob_last_pos = mob_positions;
                    if let Some(at) = proj_candidate
                        && vibration_reaches(&world, eye, at).await
                    {
                        focus.warden_investigate = Some(at);
                        focus.warden_search = 100;
                        focus.warden_listen = 40;
                        focus.warden_idle_ticks = 0;
                        attacker.play_sound(Sound::EntityWardenListening).await;
                    } else if let Some((mid, at)) = mob_candidate
                        && vibration_reaches(&world, eye, at).await
                    {
                        let entry = focus.warden_anger.entry(mid).or_insert(0);
                        let was_angry = *entry >= 80;
                        *entry = entry.saturating_add(35).min(150);
                        let anger = *entry;
                        focus.warden_investigate = Some(at);
                        focus.warden_search = 100;
                        focus.warden_listen = 40;
                        focus.warden_idle_ticks = 0;
                        if focus.warden_sniff_ticks > 0 {
                            focus.warden_sniff_ticks = 0;
                            attacker.set_pose(EntityPose::Standing).await;
                        }
                        if !was_angry && anger >= 80 {
                            attacker.play_sound(Sound::EntityWardenRoar).await;
                        } else if anger >= 40 {
                            attacker.play_sound(Sound::EntityWardenListeningAngry).await;
                        } else {
                            attacker.play_sound(Sound::EntityWardenListening).await;
                        }
                    }
                }
            }
        }

        if name == "warden" {
            let anger = focus
                .warden_anger
                .values()
                .copied()
                .max()
                .unwrap_or_default();
            if anger != focus.warden_display {
                focus.warden_display = anger;
                attacker
                    .send_meta_data(&[Metadata::new(
                        16,
                        MetaDataType::Integer,
                        VarInt(i32::from(anger)),
                    )])
                    .await;
            }
        }
        let mut selected = None;
        for (pre_dist, pre_dest, p) in candidates {
            let tracking = focus.id == Some(p.gameprofile.id);
            if focus.id.is_some() && !tracking || p.abilities.lock().await.invulnerable {
                continue;
            }
            // Warden only locks on and attacks players with anger >= 80.
            if name == "warden" {
                let anger = focus
                    .warden_anger
                    .get(&p.gameprofile.id)
                    .copied()
                    .unwrap_or(0);
                if anger < 80 {
                    continue;
                }
            }
            let (dest, dist) = if name == "warden" {
                let dest = p.position();
                (dest, pos.squared_distance_to_vec(dest))
            } else {
                (pre_dest, pre_dist)
            };
            // Enderman neutrality: stays passive until stared at in the eyes or provoked by damage.
            if name == "enderman" && !tracking {
                let hurt = provoked_by(&p)
                    || (mob.living_entity.player_hit_ticks.load(Relaxed) > 0
                        && world
                            .gamerules
                            .read()
                            .unwrap_or_else(|e| e.into_inner())
                            .universal_anger);
                if !hurt {
                    let stared = player_staring_at_enderman(&p, eye).await
                        && visible(
                            &world,
                            eye,
                            dest.add_raw(0., f64::from(p.get_entity().standing_eye_height), 0.),
                        )
                        .await;
                    if !stared {
                        continue;
                    }
                    attacker.play_sound(Sound::EntityEndermanStare).await;
                }
            }
            let check = !tracking
                || dist < 9.
                || name == "creeper"
                || ranged && wait <= 1
                || focus.ticks % 5 == 0;
            let seen = if name == "warden" {
                // Warden tracks angry targets by vibration/scent even without direct sight.
                true
            } else if check {
                visible(
                    &world,
                    eye,
                    dest.add_raw(0., f64::from(p.get_entity().standing_eye_height), 0.),
                )
                .await
            } else {
                focus.lost == 0
            };
            if !seen && (!tracking || focus.lost >= 60) {
                continue;
            }
            if seen {
                focus.last_seen = Some(dest);
                focus.lost = 0;
            } else {
                focus.lost += 1;
            }
            if !tracking && name == "warden" {
                focus.warden_recovery = focus.warden_recovery.max(40);
                focus.warden_charge = 0;
            }
            if !tracking && ranged {
                self.cooldown.store(20, Relaxed);
            }
            focus.id = Some(p.gameprofile.id);
            selected = Some((p, dist, seen));
            break;
        }
        if name == "creeper" {
            let fuse = mob.fuse.load(Relaxed);
            let prime = selected
                .as_ref()
                .is_some_and(|(_, d, seen)| *seen && *d < if fuse > 0 { 49. } else { 9. });
            if prime && fuse == 0 {
                attacker.play_sound(Sound::EntityCreeperPrimed).await;
            }
            if prime || fuse > 0 {
                let next = if prime { fuse + 1 } else { fuse - 1 };
                mob.fuse.store(next, Relaxed);
                if next == 1 || next == 0 || next == 2 || !prime {
                    attacker
                        .send_meta_data(&[Metadata::new(
                            16,
                            MetaDataType::Integer,
                            VarInt(if prime { 1 } else { -1 }),
                        )])
                        .await;
                }
                if prime {
                    mob.navigator.lock().await.cancel();
                    return;
                }
            }
        }
        let Some((target, dist, seen)) = selected else {
            if focus.id.take().is_some() {
                focus.warden_charge = 0;
                mob.navigator.lock().await.cancel();
            }
            focus.lost = 0;
            focus.last_seen = None;
            if name == "warden" {
                // Attack highest-anger non-player living mob (>= 80) when no angry player is selected.
                let angry_mob: Option<(Arc<dyn EntityBase>, f64)> = {
                    let entities = world.entities.read().await;
                    let mut chosen: Option<(Arc<dyn EntityBase>, u8, f64)> = None;
                    for (&uid, &anger) in &focus.warden_anger {
                        if anger < 80 {
                            continue;
                        }
                        if let Some(ent) = entities.get(&uid)
                            && warden_living_target(ent.get_entity().entity_type.resource_name)
                            && ent
                                .get_living_entity()
                                .is_some_and(|l| l.health.load() > 0.)
                        {
                            let d = pos.squared_distance_to_vec(ent.get_entity().pos.load());
                            if d <= self.range * self.range
                                && chosen.as_ref().is_none_or(|(_, ba, bd)| {
                                    anger > *ba || (anger == *ba && d < *bd)
                                })
                            {
                                chosen = Some((ent.clone(), anger, d));
                            }
                        }
                    }
                    chosen.map(|(ent, _, d)| (ent, d))
                };
                if let Some((mob_target, mdist)) = angry_mob {
                    let te = mob_target.get_entity();
                    let tpos = te.pos.load();
                    focus.warden_mob_target = Some(te.entity_uuid);
                    if focus.warden_sniff_ticks > 0 {
                        focus.warden_sniff_ticks = 0;
                        attacker.set_pose(EntityPose::Standing).await;
                    }
                    if focus.ticks % 4 == 1 {
                        let mut nav = mob.navigator.lock().await;
                        nav.set_progress(NavigatorGoal {
                            current_progress: pos,
                            destination: tpos,
                            speed: 0.32,
                        });
                    }
                    let delta = tpos.sub(&pos);
                    let in_range =
                        delta.x * delta.x + delta.z * delta.z <= 225. && delta.y.abs() <= 20.;
                    let reach = 1.1
                        + f64::from(
                            attacker.bounding_box_size.load().width
                                + te.bounding_box_size.load().width,
                        ) * 0.5;
                    let melee = mdist <= reach * reach
                        && visible(
                            &world,
                            eye,
                            tpos.add_raw(0., f64::from(te.standing_eye_height), 0.),
                        )
                        .await;
                    if !ai_cfg.warden_sonic_boom || !in_range {
                        if focus.warden_charge != 0 {
                            focus.warden_charge = 0;
                            focus.warden_recovery = 40;
                        }
                    } else if focus.warden_charge > 0 {
                        focus.warden_charge -= 1;
                        if focus.warden_charge == 0 {
                            focus.warden_recovery = 66;
                            self.cooldown.store(27, Relaxed);
                            attacker.play_sound(Sound::EntityWardenSonicBoom).await;
                            let start = pos.add_raw(0., 1.6, 0.);
                            let ray = tpos
                                .add_raw(0., f64::from(te.standing_eye_height), 0.)
                                .sub(&start);
                            let len = ray.length();
                            let direction = ray * (1. / len.max(0.001));
                            let steps = (len.ceil() as u32).clamp(1, 27);
                            let viewers = world.nearby_player_list(pos, 48.).await;
                            for step in 1..=steps {
                                let point = start.add(&(direction * f64::from(step)));
                                for viewer in &viewers {
                                    viewer
                                        .spawn_particle(
                                            point,
                                            Vector3::new(0., 0., 0.),
                                            0.,
                                            1,
                                            pumpkin_data::particle::Particle::SonicBoom,
                                        )
                                        .await;
                                }
                            }
                            if mob_target
                                .damage(scaled_damage(10., &diff), DamageType::SONIC_BOOM)
                                .await
                                && mob_target
                                    .get_living_entity()
                                    .is_some_and(|l| l.health.load() > 0.)
                            {
                                let velocity =
                                    te.velocity.load().add(&direction.multiply(2.5, 0.5, 2.5));
                                world
                                    .broadcast_packet_all(&CEntityVelocity::new(
                                        te.entity_id.into(),
                                        velocity,
                                    ))
                                    .await;
                            }
                        }
                        return;
                    } else if !melee
                        && focus.warden_recovery == 0
                        && self.cooldown.load(Relaxed) <= 1
                    {
                        focus.warden_charge = 34;
                        attacker.play_sound(Sound::EntityWardenSonicCharge).await;
                        return;
                    }
                    if melee && self.cooldown.load(Relaxed) == 0 {
                        self.cooldown.store(36, Relaxed);
                        focus.warden_recovery = 40;
                        world
                            .broadcast_packet_all(&CEntityAnimation::new(
                                attacker.entity_id.into(),
                                Animation::SwingMainArm as u8,
                            ))
                            .await;
                        let _ = mob_target
                            .damage(scaled_damage(30., &diff), DamageType::MOB_ATTACK)
                            .await;
                    }
                    return;
                }
                if focus.warden_mob_target.take().is_some() {
                    focus.warden_charge = 0;
                    mob.navigator.lock().await.cancel();
                }
                // Periodic scent sniffing when idle/investigating without an active target.
                if focus.warden_sniff_ticks == 0 && focus.warden_sniff_cd == 0 {
                    let has_nearby = world.has_nearby_player(pos, 24.).await || {
                        let entities = world.entities.read().await;
                        entities.values().any(|ent| {
                            let ee = ent.get_entity();
                            ee.entity_uuid != attacker.entity_uuid
                                && warden_living_target(ee.entity_type.resource_name)
                                && ent
                                    .get_living_entity()
                                    .is_some_and(|l| l.health.load() > 0.)
                                && pos.squared_distance_to_vec(ee.pos.load()) <= 576.
                        })
                    };
                    if has_nearby {
                        focus.warden_sniff_ticks = 84;
                        focus.warden_sniff_cd = 200;
                        mob.navigator.lock().await.cancel();
                        attacker.set_pose(EntityPose::Sniffing).await;
                        attacker.play_sound(Sound::EntityWardenSniff).await;
                        return;
                    }
                    focus.warden_sniff_cd = 60;
                }
                // Warden investigates suspicious vibrations (anger 40..79) even before full aggro.
                if focus.warden_sniff_ticks == 0
                    && let Some(vib_pos) = focus.warden_investigate
                {
                    if pos.squared_distance_to_vec(vib_pos) < 4.0 {
                        focus.warden_investigate = None;
                    } else {
                        let mut nav = mob.navigator.lock().await;
                        nav.set_progress(NavigatorGoal {
                            current_progress: pos,
                            destination: vib_pos,
                            speed: 0.22,
                        });
                    }
                }
            }
            return;
        };
        if name == "warden" {
            focus.warden_mob_target = None;
            if focus.warden_sniff_ticks > 0 {
                focus.warden_sniff_ticks = 0;
                attacker.set_pose(EntityPose::Standing).await;
            }
        }
        let dest = focus.last_seen.unwrap_or(pos);
        let victim = target.get_entity();
        if focus.ticks % 4 == 1 {
            attacker
                .look_at(dest.add_raw(
                    0.,
                    f64::from(victim.standing_eye_height) - f64::from(attacker.standing_eye_height),
                    0.,
                ))
                .await;
        }
        let mut navigator = mob.navigator.lock().await;
        // A chase refreshes the goal each tick. Preserve the A* route between replans.
        let speed = match name {
            "ender_dragon" => 0.55,
            "wither" => 0.35,
            "warden" => 0.32,
            "enderman" => 0.31,
            "spider" | "cave_spider" => 0.29,
            "vindicator" | "endermite" | "piglin_brute" => 0.3,
            "creeper" => 0.25,
            "zombie" | "husk" | "drowned" | "zombie_villager" => 0.23,
            "skeleton" | "stray" | "bogged" => 0.25,
            "ghast" | "blaze" => 0.24,
            _ => 0.23,
        };
        // Boss & flying altitude/orbital movement targets
        if name == "ender_dragon" {
            let swoop = focus.ticks % 120 < 35;
            let goal_pos = if swoop {
                dest.add_raw(0.0, 1.5, 0.0)
            } else {
                let angle = f64::from(focus.ticks) * 0.045;
                dest.add_raw(angle.cos() * 18.0, 8.0, angle.sin() * 18.0)
            };
            navigator.set_progress(NavigatorGoal {
                current_progress: pos,
                destination: goal_pos,
                speed,
            });
        } else if name == "ghast" {
            navigator.set_progress(NavigatorGoal {
                current_progress: pos,
                destination: dest.add_raw(0.0, 8.0, 0.0),
                speed,
            });
        } else if name == "wither" {
            navigator.set_progress(NavigatorGoal {
                current_progress: pos,
                destination: dest.add_raw(0.0, 5.0, 0.0),
                speed,
            });
        } else if name == "blaze" {
            navigator.set_progress(NavigatorGoal {
                current_progress: pos,
                destination: dest.add_raw(0.0, 3.0, 0.0),
                speed,
            });
        } else if !seen || !ranged || dist > 225. {
            navigator.set_progress(NavigatorGoal {
                current_progress: pos,
                destination: dest,
                speed,
            });
        } else if dist < 36. {
            navigator.set_progress(NavigatorGoal {
                current_progress: pos,
                destination: pos.add(&pos.sub(&dest)),
                speed: 0.14,
            });
        } else if ai_cfg.skeleton_strafing && matches!(name, "skeleton" | "stray" | "bogged") {
            // Skeleton strafing around target at optimal bow range.
            let dir = dest.sub(&pos);
            let sign = if (focus.ticks / 40) % 2 == 0 {
                1.0
            } else {
                -1.0
            };
            let strafe = Vector3::new(-dir.z * sign, 0.0, dir.x * sign);
            navigator.set_progress(NavigatorGoal {
                current_progress: pos,
                destination: pos.add(&strafe),
                speed: 0.16,
            });
        } else {
            navigator.cancel();
        }
        drop(navigator);

        if ai_cfg.enderman_teleport && name == "enderman" && focus.ticks % 70 == 0 && dist > 16. {
            teleport_enderman(&world, attacker, dest).await;
        }

        // Spider leaping pounce
        if ai_cfg.spider_climbing_and_leap
            && matches!(name, "spider" | "cave_spider")
            && seen
            && dist > 4.0
            && dist < 36.0
            && attacker.on_ground.load(Relaxed)
            && focus.ticks % 35 == 0
        {
            let d = dest.sub(&pos);
            let horiz = d.x.hypot(d.z).max(0.01);
            attacker
                .set_velocity(Vector3::new(d.x / horiz * 0.45, 0.42, d.z / horiz * 0.45))
                .await;
        }

        if name == "warden" {
            let delta = dest.sub(&pos);
            let in_range = delta.x * delta.x + delta.z * delta.z <= 225. && delta.y.abs() <= 20.;
            let reach = 1.1
                + f64::from(
                    attacker.bounding_box_size.load().width + victim.bounding_box_size.load().width,
                ) * 0.5;
            let melee = dist <= reach * reach
                && visible(
                    &world,
                    eye,
                    dest.add_raw(0., f64::from(victim.standing_eye_height), 0.),
                )
                .await;
            if !ai_cfg.warden_sonic_boom || !in_range || !eligible(&target) {
                if focus.warden_charge != 0 {
                    focus.warden_charge = 0;
                    focus.warden_recovery = 40;
                }
            } else if focus.warden_charge > 0 {
                focus.warden_charge -= 1;
                if focus.warden_charge == 0 {
                    focus.warden_recovery = 66;
                    self.cooldown.store(27, Relaxed);
                    attacker.play_sound(Sound::EntityWardenSonicBoom).await;
                    let start = pos.add_raw(0., 1.6, 0.);
                    let ray = dest
                        .add_raw(0., f64::from(victim.standing_eye_height), 0.)
                        .sub(&start);
                    let len = ray.length();
                    let direction = ray * (1. / len.max(0.001));
                    let steps = (len.ceil() as u32).clamp(1, 27);
                    // Resolve local viewers once, not once per particle across the whole world.
                    let viewers = world.nearby_player_list(pos, 48.).await;
                    for step in 1..=steps {
                        let point = start.add(&(direction * f64::from(step)));
                        for viewer in &viewers {
                            viewer
                                .spawn_particle(
                                    point,
                                    Vector3::new(0., 0., 0.),
                                    0.,
                                    1,
                                    pumpkin_data::particle::Particle::SonicBoom,
                                )
                                .await;
                        }
                    }
                    if target
                        .damage(scaled_damage(10., &diff), DamageType::SONIC_BOOM)
                        .await
                        && target.living_entity.health.load() > 0.
                    {
                        let velocity = victim
                            .velocity
                            .load()
                            .add(&direction.multiply(2.5, 0.5, 2.5));
                        world
                            .broadcast_packet_all(&CEntityVelocity::new(
                                victim.entity_id.into(),
                                velocity,
                            ))
                            .await;
                    }
                }
                return;
            } else if !melee && focus.warden_recovery == 0 && self.cooldown.load(Relaxed) <= 1 {
                focus.warden_charge = 34;
                attacker.play_sound(Sound::EntityWardenSonicCharge).await;
                return;
            }
            if !melee {
                return;
            }
        }

        // Witch splash potion attacks
        if name == "witch" {
            if seen && dist <= 144.0 && self.cooldown.load(Relaxed) <= 1 && eligible(&target) {
                self.cooldown.store(60, Relaxed);
                attacker.play_sound(Sound::EntityWitchThrow).await;
                let roll = rand::random::<u8>() % 3;
                match roll {
                    0 => {
                        target.receive_effect(EffectType::Poison, 200, 0, 1.0).await;
                    }
                    1 => {
                        target
                            .receive_effect(EffectType::Slowness, 200, 0, 1.0)
                            .await;
                    }
                    _ => {
                        target
                            .damage(scaled_damage(6.0, &diff), DamageType::MAGIC)
                            .await;
                    }
                }
                return;
            }
        }

        // Evoker Vex summoning & Evoker Fangs burst
        if name == "evoker"
            && seen
            && dist <= 256.0
            && self.cooldown.load(Relaxed) <= 1
            && eligible(&target)
        {
            self.cooldown.store(90, Relaxed);
            if dist <= 36.0 {
                attacker.play_sound(Sound::EntityEvokerPrepareAttack).await;
                target
                    .damage(scaled_damage(6.0, &diff), DamageType::MAGIC)
                    .await;
            } else {
                attacker.play_sound(Sound::EntityEvokerPrepareSummon).await;
                let nearby_vex = {
                    let entities = world.entities.read().await;
                    entities
                        .values()
                        .filter(|e| {
                            e.get_entity().entity_type == EntityType::VEX
                                && e.get_entity().pos.load().squared_distance_to_vec(pos) < 400.0
                        })
                        .count()
                };
                if nearby_vex < 4 {
                    for dx in [-1.5, 1.5] {
                        let vex = crate::entity::mob::from_type(
                            EntityType::VEX,
                            pos.add_raw(dx, 1.5, 0.0),
                            &world,
                        )
                        .await;
                        world.spawn_entity(vex).await;
                    }
                }
            }
            return;
        }

        if !seen || self.cooldown.load(Relaxed) > 1 || !eligible(&target) || name == "creeper" {
            return;
        }
        if name == "ender_dragon" && dist > 36.0 && dist <= 1600.0 {
            self.cooldown.store(70, Relaxed);
            shoot(mob, eye, dest, &diff).await;
            return;
        }
        if ranged {
            let max_ranged_sq = match name {
                "ghast" | "wither" => 3600.0,
                _ => 225.0,
            };
            if dist <= max_ranged_sq {
                self.cooldown.store(
                    match name {
                        "pillager" => 50,
                        "ghast" => 60,
                        "wither" => 30,
                        "blaze" => 55,
                        _ if diff == Difficulty::Hard => 20,
                        _ => 40,
                    },
                    Relaxed,
                );
                if name == "blaze" {
                    for _ in 0..ai_cfg.blaze_volley_count {
                        shoot(mob, eye, dest, &diff).await;
                    }
                } else {
                    shoot(mob, eye, dest, &diff).await;
                }
            }
            return;
        }
        let width = f64::from(attacker.bounding_box_size.load().width);
        let reach = 1.1 + width * 0.5 + f64::from(victim.bounding_box_size.load().width) * 0.5;
        if dist > reach * reach {
            return;
        }
        if name == "warden" {
            self.cooldown.store(37, Relaxed);
            focus.warden_recovery = 40;
        } else {
            self.cooldown.store(20, Relaxed);
        }
        let base = match name {
            "warden" => 30.,
            "ender_dragon" => 10.,
            "enderman" => 7.,
            "spider" | "cave_spider" | "silverfish" | "endermite" => 2.,
            "wither_skeleton" => 8.,
            "ravager" => 12.,
            "hoglin" | "zoglin" | "vex" | "guardian" => 6.,
            "vindicator" | "piglin_brute" => 13.,
            "elder_guardian" => 8.,
            "slime" | "magma_cube" => 4.,
            _ => 3.,
        };
        world
            .broadcast_packet_all(&CEntityAnimation::new(
                attacker.entity_id.into(),
                Animation::SwingMainArm as u8,
            ))
            .await;
        let hit = target
            .take_hit_with_breach(
                scaled_damage(base, &diff),
                DamageType::MOB_ATTACK,
                false,
                0,
                Some(attacker.pos.load()),
                if name == "warden" { 100 } else { 0 },
            )
            .await;
        if hit && target.living_entity.health.load() > 0. {
            target.thorns(mob).await;
            match name {
                "cave_spider" => {
                    target.receive_effect(EffectType::Poison, 140, 0, 1.0).await;
                }
                "wither_skeleton" => {
                    target.receive_effect(EffectType::Wither, 200, 0, 1.0).await;
                }
                "husk" => {
                    target.receive_effect(EffectType::Hunger, 140, 0, 1.0).await;
                }
                _ => {}
            }
            let saved = victim.velocity.load();
            let kb = if matches!(name, "ender_dragon" | "warden" | "ravager") {
                1.0
            } else {
                0.4
            };
            victim.knockback(kb, pos.x - dest.x, pos.z - dest.z);
            let velocity = victim.velocity.swap(saved);
            world
                .broadcast_packet_all(&CEntityVelocity::new(victim.entity_id.into(), velocity))
                .await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wall_blocks_melee_but_slab_below_eyes_does_not() {
        let a = Vector3::new(-0.4, 1.7, 0.5);
        let b = Vector3::new(1.1, 1.6, 0.5);
        assert!(intersects(
            a,
            b,
            &BoundingBox::new_array([0., 1., 0.], [0.1, 2., 1.])
        ));
        assert!(!intersects(
            a,
            b,
            &BoundingBox::new_array([0., 0., 0.], [1., 0.5, 1.])
        ));
    }
    #[test]
    fn peaceful_disables_damage() {
        assert_eq!(scaled_damage(3., &Difficulty::Peaceful), 0.);
        assert_eq!(scaled_damage(3., &Difficulty::Normal), 3.);
    }
}

async fn teleport_enderman(world: &World, attacker: &crate::entity::Entity, around: Vector3<f64>) {
    let base_y = around.y.floor() as i32;
    for _ in 0..8 {
        let tx = around.x + (rand::random::<f64>() - 0.5) * 16.0;
        let tz = around.z + (rand::random::<f64>() - 0.5) * 16.0;
        let bx = tx.floor() as i32;
        let bz = tz.floor() as i32;
        let (key, rel) = BlockPos::new(bx, base_y, bz).chunk_and_chunk_relative_position();
        let Some(chunk) = world.level.try_get_chunk(key).map(|c| c.value().clone()) else {
            continue;
        };
        let mut col = [0u16; 8];
        {
            let guard = chunk.read().await;
            let rx = rel.x as usize;
            let rz = rel.z as usize;
            for (i, state) in col.iter_mut().enumerate() {
                *state =
                    crate::entity::ai::path::chunk_block_at(&guard, rx, base_y - 3 + i as i32, rz);
            }
        }
        for dy in [0, 1, -1, 2, -2] {
            let idx = (dy + 2) as usize;
            let below = col[idx];
            let feet = col[idx + 1];
            let head = col[idx + 2];
            let top = col[idx + 3];
            let p = BlockPos::new(bx, base_y + dy, bz);
            if below != 0
                && !collision_shapes(below).unwrap_or_default().is_empty()
                && feet == 0
                && head == 0
                && top == 0
                && world.worldborder.lock().await.contains_block(&p)
            {
                attacker.play_sound(Sound::EntityEndermanTeleport).await;
                attacker
                    .teleport(
                        Vector3::new(
                            f64::from(p.0.x) + 0.5,
                            f64::from(p.0.y),
                            f64::from(p.0.z) + 0.5,
                        ),
                        attacker.yaw.load(),
                        attacker.pitch.load(),
                    )
                    .await;
                attacker.play_sound(Sound::EntityEndermanTeleport).await;
                return;
            }
        }
    }
}

async fn shoot(mob: &MobEntity, eye: Vector3<f64>, target: Vector3<f64>, diff: &Difficulty) {
    let e = mob.get_entity();
    let world = e.world.read().await.clone();
    let (proj_type, speed, damage, sound, gravity_arc) = match e.entity_type {
        EntityType::BLAZE => (
            EntityType::SMALL_FIREBALL,
            1.0,
            5.0,
            Sound::EntityBlazeShoot,
            false,
        ),
        EntityType::GHAST => (
            EntityType::FIREBALL,
            1.0,
            6.0,
            Sound::EntityGhastShoot,
            false,
        ),
        EntityType::WITHER => (
            EntityType::WITHER_SKULL,
            1.1,
            8.0,
            Sound::EntityWitherShoot,
            false,
        ),
        EntityType::ENDER_DRAGON => (
            EntityType::DRAGON_FIREBALL,
            1.1,
            8.0,
            Sound::EntityEnderDragonShoot,
            false,
        ),
        _ => (EntityType::ARROW, 1.6, 4.0, Sound::EntityArrowShoot, true),
    };
    let start = eye.add_raw(0., -0.1, 0.);
    let mut aim = target.add_raw(0., 0.8, 0.).sub(&start);
    if gravity_arc {
        aim.y += 0.025 * (aim.x.hypot(aim.z) / speed).powi(2);
    }
    let scale = speed / aim.length().max(0.01);
    let spread = match diff {
        Difficulty::Hard => 0.03,
        Difficulty::Normal => 0.07,
        _ => 0.11,
    };
    let jitter = || (rand::random::<f64>() - rand::random::<f64>()) * spread;
    let v = aim
        .multiply(scale, scale, scale)
        .add_raw(jitter(), jitter(), jitter());
    let entity = world.create_entity(start, proj_type);
    entity
        .spawn_data
        .store(e.entity_id + i32::from(gravity_arc), Relaxed);
    entity.velocity.store(v);
    entity.set_rotation(
        v.x.atan2(v.z).to_degrees() as f32,
        v.y.atan2(v.x.hypot(v.z)).to_degrees() as f32,
    );
    world
        .spawn_entity(Arc::new(crate::entity::shots::Shot {
            player_owned: false,
            entity,
            owner: e.entity_id,
            pickup: None,
            effects: Default::default(),
            damage,
            age: Default::default(),
        }))
        .await;
    e.play_sound(sound).await;
}

pub(crate) async fn detonate(mob: &MobEntity, server: &crate::server::Server) {
    let e = mob.get_entity();
    let world = e.world.read().await.clone();
    let pos = e.pos.load();
    e.remove().await;
    let grief = world
        .gamerules
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .mob_griefing
        && pumpkin_config::advanced_config()
            .blocks
            .creeper_block_damage;
    let charged = mob.special.variant.load(Relaxed);
    mob.living_entity.death_effects().await;
    world
        .entity_explosion(
            server,
            e.entity_id,
            pos,
            if charged { 6. } else { 3. },
            true,
            grief,
            charged,
        )
        .await;
}

fn warden_projectile(name: &str) -> bool {
    matches!(
        name,
        "arrow"
            | "spectral_arrow"
            | "trident"
            | "snowball"
            | "egg"
            | "ender_pearl"
            | "potion"
            | "experience_bottle"
            | "wind_charge"
            | "fireball"
            | "small_fireball"
            | "firework_rocket"
    )
}

fn warden_living_target(name: &str) -> bool {
    !matches!(name, "warden" | "armor_stand" | "end_crystal" | "player")
        && !crate::entity::riding::vehicle(name)
}
