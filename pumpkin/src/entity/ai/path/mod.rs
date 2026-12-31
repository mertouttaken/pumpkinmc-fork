pub mod astar;

use pumpkin_protocol::client::play::CUpdateEntityPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_util::math::{
    boundingbox::{BoundingBox, EntityDimensions},
    position::BlockPos,
};
use pumpkin_world::{
    block::registry::collision_shapes,
    chunk::{ChunkBlocks, ChunkData, SubchunkBlocks},
};
use std::sync::atomic::Ordering;

use crate::entity::{Entity, living::LivingEntity};

#[derive(Default)]
pub struct Navigator {
    current_goal: Option<NavigatorGoal>,
    vertical_speed: f64,
    drift: [f64; 2],
    walking: [f64; 2],
    detour: u8,
    side: f64,
    waypoints: Vec<BlockPos>,
    waypoint_idx: usize,
    repath_cooldown: u8,
    cached_dest: Option<BlockPos>,
    idle_target: Option<Vector3<f64>>,
    shapes_scratch: Vec<BoundingBox>,
}

pub struct NavigatorGoal {
    pub current_progress: Vector3<f64>,
    pub destination: Vector3<f64>,
    pub speed: f64,
}

#[inline]
pub(crate) fn chunk_block_at(chunk: &ChunkData, rx: usize, y: i32, rz: usize) -> u16 {
    debug_assert!(rx < 16 && rz < 16);
    if !(-64..320).contains(&y) {
        return 0;
    }
    match &chunk.blocks {
        ChunkBlocks::Homogeneous(block) => *block,
        ChunkBlocks::Subchunks(subchunks) => {
            let abs_y = (y + 64) as usize;
            match &subchunks[abs_y >> 4] {
                SubchunkBlocks::Homogeneous(block) => *block,
                SubchunkBlocks::Heterogeneous(blocks) => {
                    blocks[((abs_y & 15) << 8) | (rz << 4) | rx]
                }
            }
        }
    }
}

pub(crate) async fn loaded_state(world: &crate::world::World, at: BlockPos) -> Option<u16> {
    let (key, relative) = at.chunk_and_chunk_relative_position();
    let chunk = world.level.try_get_chunk(key)?.value().clone();
    if !(-64..320).contains(&at.0.y) {
        return Some(0);
    }
    let guard = chunk.read().await;
    Some(chunk_block_at(
        &guard,
        relative.x as usize,
        at.0.y,
        relative.z as usize,
    ))
}

impl Navigator {
    pub fn is_idle(&self) -> bool {
        self.current_goal.is_none()
    }

    pub fn set_progress(&mut self, goal: NavigatorGoal) {
        self.current_goal = Some(goal);
    }

    pub fn cancel(&mut self) {
        self.current_goal = None;
        self.waypoints.clear();
        self.waypoint_idx = 0;
        self.cached_dest = None;
        self.repath_cooldown = 0;
    }

    pub async fn tick(&mut self, living: &LivingEntity) {
        let speed_scale = living
            .get_effect(pumpkin_data::entity::EffectType::Slowness)
            .await
            .map_or(1., |effect| {
                (1.0 - 0.15 * (1. + f64::from(effect.amplifier))).max(0.)
            });
        if let Some(goal) = self.current_goal.as_mut()
            && crate::entity::mob::walks(living.entity.entity_type)
        {
            goal.speed *= speed_scale;
        }
        let entity = &living.entity;
        if !crate::entity::mob::walks(entity.entity_type) {
            if !pumpkin_config::advanced_config()
                .mob_ai
                .flying_and_aquatic_ai
            {
                self.current_goal = None;
                return;
            }
            let world = entity.world.read().await.clone();
            let pos = entity.pos.load();
            let aquatic = matches!(
                entity.entity_type.resource_name,
                "cod"
                    | "salmon"
                    | "squid"
                    | "glow_squid"
                    | "tropical_fish"
                    | "axolotl"
                    | "guardian"
                    | "elder_guardian"
                    | "dolphin"
                    | "tadpole"
                    | "pufferfish"
            );
            let goal = self.current_goal.take();
            let (dest, speed) = if let Some(g) = goal {
                self.idle_target = None;
                (g.destination, g.speed.max(0.18) * speed_scale)
            } else {
                // Gentle 3D wander for idle flying & aquatic mobs
                let need_new = self
                    .idle_target
                    .is_none_or(|t| t.squared_distance_to_vec(pos) < 2.25);
                if need_new && rand::random::<u8>() % 20 == 0 {
                    let dx = (rand::random::<f64>() - 0.5) * 12.0;
                    let dy = (rand::random::<f64>() - 0.5) * if aquatic { 4.0 } else { 6.0 };
                    let dz = (rand::random::<f64>() - 0.5) * 12.0;
                    self.idle_target = Some(pos.add_raw(dx, dy, dz));
                }
                let Some(t) = self.idle_target else {
                    return;
                };
                (t, if aquatic { 0.14 } else { 0.2 })
            };

            let ai_cfg = &pumpkin_config::advanced_config().mob_ai;
            if self.repath_cooldown > 0 {
                self.repath_cooldown -= 1;
            }
            let mut steer_dest = dest;
            if ai_cfg.astar_enabled && pos.squared_distance_to_vec(dest) >= 4.0 {
                let start_block = BlockPos::floored(pos.x, pos.y, pos.z);
                let dest_block = BlockPos::floored(dest.x, dest.y, dest.z);
                let dest_moved = self
                    .cached_dest
                    .is_none_or(|c| c.0.squared_distance_to_vec(dest_block.0) > 6);
                if self.repath_cooldown == 0
                    && (dest_moved || self.waypoint_idx >= self.waypoints.len())
                {
                    if let Some(path) = astar::find_path_3d(
                        &world,
                        start_block,
                        dest_block,
                        aquatic,
                        ai_cfg.astar_max_expansions,
                    )
                    .await
                    {
                        self.waypoints = path;
                        self.waypoint_idx = 0;
                        self.cached_dest = Some(dest_block);
                    } else {
                        self.waypoints.clear();
                        self.waypoint_idx = 0;
                        self.cached_dest = None;
                    }
                    self.repath_cooldown = ai_cfg.astar_repath_interval_ticks;
                }
                while self.waypoint_idx < self.waypoints.len() {
                    let wp = self.waypoints[self.waypoint_idx];
                    let wp_vec = Vector3::new(
                        f64::from(wp.0.x) + 0.5,
                        f64::from(wp.0.y) + 0.2,
                        f64::from(wp.0.z) + 0.5,
                    );
                    if pos.squared_distance_to_vec(wp_vec) < 0.75 {
                        self.waypoint_idx += 1;
                    } else {
                        steer_dest = wp_vec;
                        break;
                    }
                }
            }

            let delta = steer_dest.sub(&pos);
            let dist = delta.length();
            if dist <= 0.35 {
                self.idle_target = None;
                return;
            }
            let step = speed.min(dist) / dist;
            let next = pos.add(&delta.multiply(step, step, step));
            let height = f64::from(entity.bounding_box_size.load().height);
            let y0 = next.y.floor() as i32;
            let y1 = (next.y + height * 0.9).floor() as i32;
            let (key, rel) = BlockPos::new(next.x.floor() as i32, y0, next.z.floor() as i32)
                .chunk_and_chunk_relative_position();
            let Some(chunk) = world.level.try_get_chunk(key).map(|c| c.value().clone()) else {
                self.idle_target = None;
                return;
            };
            let (id0, id1) = if (-64..320).contains(&y0) || (-64..320).contains(&y1) {
                let guard = chunk.read().await;
                let rx = rel.x as usize;
                let rz = rel.z as usize;
                let id0 = chunk_block_at(&guard, rx, y0, rz);
                let id1 = if y1 == y0 {
                    id0
                } else {
                    chunk_block_at(&guard, rx, y1, rz)
                };
                (id0, id1)
            } else {
                (0, 0)
            };
            for id in [id0, id1] {
                if aquatic
                    && pumpkin_world::block::registry::get_block_id_by_state_id(id)
                        != Some(pumpkin_data::block::Block::WATER.id)
                    || !collision_shapes(id).unwrap_or_default().is_empty()
                {
                    self.idle_target = None;
                    return;
                }
            }
            let yaw = (-delta.x).atan2(delta.z).to_degrees() as f32;
            let pitch = (-delta.y).atan2(delta.x.hypot(delta.z)).to_degrees() as f32;
            entity.set_rotation(yaw, pitch);
            entity.teleport(next, yaw, pitch).await;
            return;
        }
        let pos = entity.pos.load();
        living.last_pos.store(pos);
        // Refresh 3D A* waypoints periodically for ground/climbing mobs when chasing a distant goal.
        if self.repath_cooldown > 0 {
            self.repath_cooldown -= 1;
        }
        let ai_cfg = &pumpkin_config::advanced_config().mob_ai;
        if ai_cfg.astar_enabled
            && let Some(goal) = &mut self.current_goal
        {
            let start_block = BlockPos::floored(pos.x, pos.y, pos.z);
            let dest_block =
                BlockPos::floored(goal.destination.x, goal.destination.y, goal.destination.z);
            let dist_sq = start_block.0.squared_distance_to_vec(dest_block.0);
            if dist_sq >= 4 {
                let dest_moved = self
                    .cached_dest
                    .is_none_or(|c| c.0.squared_distance_to_vec(dest_block.0) > 6);
                if self.repath_cooldown == 0
                    && (dest_moved || self.waypoint_idx >= self.waypoints.len())
                {
                    let world = entity.world.read().await.clone();
                    let can_climb = ai_cfg.spider_climbing_and_leap
                        && matches!(entity.entity_type.resource_name, "spider" | "cave_spider");
                    if let Some(path) = astar::find_path(
                        &world,
                        start_block,
                        dest_block,
                        can_climb,
                        ai_cfg.astar_max_expansions,
                    )
                    .await
                    {
                        self.waypoints = path;
                        self.waypoint_idx = 0;
                        self.cached_dest = Some(dest_block);
                    } else {
                        self.waypoints.clear();
                        self.waypoint_idx = 0;
                        self.cached_dest = None;
                    }
                    self.repath_cooldown = ai_cfg.astar_repath_interval_ticks;
                }
                while self.waypoint_idx < self.waypoints.len() {
                    let wp = self.waypoints[self.waypoint_idx];
                    let wp_vec = Vector3::new(
                        f64::from(wp.0.x) + 0.5,
                        f64::from(wp.0.y),
                        f64::from(wp.0.z) + 0.5,
                    );
                    if entity.pos.load().squared_distance_to_vec(wp_vec) < 0.65 {
                        self.waypoint_idx += 1;
                    } else {
                        goal.destination = wp_vec;
                        break;
                    }
                }
            }
        }
        if let Some(goal) = &mut self.current_goal
            && !matches!(entity.entity_type.resource_name, "spider" | "cave_spider")
        {
            let world = entity.world.read().await.clone();
            if let Some(id) = loaded_state(&world, entity.block_pos.load()).await
                && id == pumpkin_data::block::Block::COBWEB.default_state_id
            {
                goal.speed *= if living
                    .has_effect(pumpkin_data::entity::EffectType::Weaving)
                    .await
                {
                    0.5
                } else {
                    0.25
                };
            }
        }
        self.move_body(entity, 0.08, true).await;
        // Spider wall-climbing: boost upward when pressed against a wall while moving.
        if ai_cfg.spider_climbing_and_leap
            && matches!(entity.entity_type.resource_name, "spider" | "cave_spider")
            && entity.horizontal_collision.load(Ordering::Relaxed)
        {
            self.vertical_speed = 0.22;
        }
    }

    pub(crate) async fn move_body(&mut self, entity: &Entity, gravity: f64, can_step: bool) {
        let start = entity.pos.load();
        let started_grounded = entity.on_ground.load(Ordering::Relaxed);
        let mut motion = entity.velocity.swap(Vector3::new(0., 0., 0.));
        if motion.x != 0. || motion.z != 0. {
            self.drift = [motion.x, motion.z];
            self.walking = [0.; 2];
        }
        motion.x = self.drift[0];
        motion.z = self.drift[1];
        motion.y = if motion.y > 0. {
            motion.y.min(1.)
        } else {
            let gravity = if entity.item_traits.get().is_some_and(|d| d.no_gravity) {
                0.
            } else {
                gravity
            };
            ((self.vertical_speed + motion.y - gravity) * 0.98).max(-3.92)
        };
        let world = entity.world.read().await.clone();
        let mut steering_active = false;
        // Keep normal walking momentum separate from knockback and item drift.
        let chasing = can_step
            && super::goal::target_goal::TargetGoal::range_for(entity.entity_type.resource_name)
                .is_some();
        if chasing {
            motion.x += self.walking[0];
            motion.z += self.walking[1];
        }
        // TargetGoal renews the goal every tick. Apply gravity even without a target.
        if let Some(goal) = self.current_goal.take() {
            let x = goal.destination.x - start.x;
            let z = goal.destination.z - start.z;
            let distance = x.hypot(z);
            if distance > 1.0 && motion.y <= 0.0 {
                let steering = if chasing {
                    // MoveControl sets both forward input and movement speed. Normal ground
                    // friction (0.6) gives a unit friction factor and 0.546 horizontal drag.
                    let input = (goal.speed * 0.98).min(1.);
                    input * if started_grounded { goal.speed } else { 0.02 }
                } else if started_grounded {
                    goal.speed
                } else {
                    goal.speed * 0.2
                };
                let speed = steering.min(distance - 1.0) / distance;
                let (dx, dz) = if self.detour > 0 {
                    self.detour -= 1;
                    (-z * self.side * speed, x * self.side * speed)
                } else {
                    (x * speed, z * speed)
                };
                let ahead = BlockPos::floored(
                    start.x + dx * 0.9 / steering,
                    start.y,
                    start.z + dz * 0.9 / steering,
                );
                let mut safe = !started_grounded;
                if started_grounded && ahead.0.y >= -64 && ahead.0.y - 4 < 320 {
                    let (key, rel) = ahead.chunk_and_chunk_relative_position();
                    if let Some(chunk) = world.level.try_get_chunk(key).map(|c| c.value().clone()) {
                        let guard = chunk.read().await;
                        let rx = rel.x as usize;
                        let rz = rel.z as usize;
                        for down in 0..=4 {
                            let id = chunk_block_at(&guard, rx, ahead.0.y - down, rz);
                            if id == 0 {
                                continue;
                            }
                            if pumpkin_world::block::registry::get_block_id_by_state_id(id)
                                .is_some_and(|bid| {
                                    use pumpkin_data::block::Block;
                                    bid == Block::LAVA.id
                                        || bid == Block::FIRE.id
                                        || bid == Block::CACTUS.id
                                        || bid == Block::MAGMA_BLOCK.id
                                        || bid == Block::SWEET_BERRY_BUSH.id
                                        || bid == Block::CAMPFIRE.id
                                })
                            {
                                break;
                            }
                            if !collision_shapes(id).unwrap_or_default().is_empty() {
                                safe = true;
                                break;
                            }
                        }
                    }
                }
                if safe {
                    if chasing {
                        self.walking[0] += dx;
                        self.walking[1] += dz;
                    }
                    motion.x += dx;
                    motion.z += dz;
                    steering_active = true;
                } else {
                    self.detour = 10;
                    self.side = if rand::random() { 1. } else { -1. };
                }
            }
        }
        motion.x = motion.x.clamp(-1., 1.);
        motion.z = motion.z.clamp(-1., 1.);
        let Some((pos, grounded, vy)) = resolve_loaded_into(
            &world,
            entity,
            start,
            motion,
            can_step,
            started_grounded,
            &mut self.shapes_scratch,
        )
        .await
        else {
            return;
        };
        if steering_active && grounded && (pos.x - start.x).hypot(pos.z - start.z) < 0.005 {
            self.side = if self.detour > 0 {
                -self.side
            } else if rand::random() {
                1.
            } else {
                -1.
            };
            self.detour = 14;
        }
        self.vertical_speed = vy;
        // Friction applies from the surface the entity started this tick on.
        let drag = if can_step {
            if started_grounded { 0.91 * 0.6 } else { 0.91 }
        } else if grounded {
            0.55
        } else {
            0.83
        };
        for (speed, moved) in self
            .walking
            .iter_mut()
            .zip([pos.x - start.x, pos.z - start.z])
        {
            *speed = if moved.abs() < 1e-7 || speed.abs() < 0.003 {
                0.
            } else {
                *speed * drag
            };
        }
        for (speed, moved) in self
            .drift
            .iter_mut()
            .zip([pos.x - start.x, pos.z - start.z])
        {
            *speed = if moved.abs() < 1e-7 || speed.abs() < 0.003 {
                0.0
            } else {
                *speed * drag
            };
        }
        let was_grounded = entity.on_ground.swap(grounded, Ordering::Relaxed);
        if pos == start && was_grounded == grounded {
            return;
        }
        entity.set_pos(pos);
        // Quantize endpoints separately to avoid accumulating rounding errors.
        let delta = |a: f64, b: f64| ((b * 4096.).round() - (a * 4096.).round()) as i16;
        entity
            .tracked(
                &world,
                &CUpdateEntityPos::new(
                    entity.entity_id.into(),
                    Vector3::new(
                        delta(start.x, pos.x),
                        delta(start.y, pos.y),
                        delta(start.z, pos.z),
                    ),
                    grounded,
                ),
            )
            .await;
    }
}

pub(crate) async fn resolve_loaded(
    world: &crate::world::World,
    entity: &Entity,
    start: Vector3<f64>,
    motion: Vector3<f64>,
    can_step: bool,
) -> Option<(Vector3<f64>, bool, f64)> {
    let mut shapes = Vec::new();
    resolve_loaded_into(world, entity, start, motion, can_step, false, &mut shapes).await
}

async fn resolve_loaded_into(
    world: &crate::world::World,
    entity: &Entity,
    start: Vector3<f64>,
    motion: Vector3<f64>,
    can_step: bool,
    started_grounded: bool,
    shapes: &mut Vec<BoundingBox>,
) -> Option<(Vector3<f64>, bool, f64)> {
    let size = entity.bounding_box_size.load();
    let radius = f64::from(size.width) * 0.5;
    let end = start + motion;
    shapes.clear();
    let horizontal_idle = motion.x == 0.0 && motion.z == 0.0;
    // Include tall shapes below the feet and headroom for a one-block step.
    let bottom = (start.y.min(end.y).floor() as i32 - 1).max(-64);
    let top = if horizontal_idle && motion.y <= 0.0 && started_grounded {
        // Resting grounded entity with zero horizontal velocity only needs floor support check.
        (start.y.floor() as i32).min(319)
    } else {
        (((start.y + 1.).max(end.y) + f64::from(size.height)).floor() as i32).min(319)
    };
    let min_x = (start.x.min(end.x) - radius).floor() as i32;
    let max_x = (start.x.max(end.x) + radius).floor() as i32;
    let min_z = (start.z.min(end.z) - radius).floor() as i32;
    let max_z = (start.z.max(end.z) + radius).floor() as i32;

    let mut collect_region = |chunk: &ChunkData, x0: i32, x1: i32, z0: i32, z1: i32| {
        if bottom > top {
            return;
        }
        match &chunk.blocks {
            ChunkBlocks::Homogeneous(0) => {}
            ChunkBlocks::Homogeneous(state) => {
                let col_shapes = collision_shapes(*state).unwrap_or_default();
                if col_shapes.is_empty() {
                    return;
                }
                for x in x0..=x1 {
                    for z in z0..=z1 {
                        for y in bottom..=top {
                            let base = BoundingBox::from_block_raw(&BlockPos::new(x, y, z));
                            for shape in col_shapes.iter() {
                                shapes.push(
                                    base.offset(BoundingBox::new_array(shape.min, shape.max)),
                                );
                            }
                        }
                    }
                }
            }
            ChunkBlocks::Subchunks(subchunks) => {
                let abs_bottom = (bottom + 64) as usize;
                let abs_top = (top + 64) as usize;
                let min_sec = abs_bottom >> 4;
                let max_sec = abs_top >> 4;
                for x in x0..=x1 {
                    let rx = x.rem_euclid(16) as usize;
                    for z in z0..=z1 {
                        let rz = z.rem_euclid(16) as usize;
                        let xz = (rz << 4) | rx;
                        for sec in min_sec..=max_sec {
                            let ly_start = if sec == min_sec { abs_bottom & 15 } else { 0 };
                            let ly_end = if sec == max_sec { abs_top & 15 } else { 15 };
                            let sec_base_y = (sec as i32) * 16 - 64;
                            match &subchunks[sec] {
                                SubchunkBlocks::Homogeneous(0) => continue,
                                SubchunkBlocks::Homogeneous(state) => {
                                    let col_shapes = collision_shapes(*state).unwrap_or_default();
                                    if col_shapes.is_empty() {
                                        continue;
                                    }
                                    for ly in ly_start..=ly_end {
                                        let y = sec_base_y + ly as i32;
                                        let base =
                                            BoundingBox::from_block_raw(&BlockPos::new(x, y, z));
                                        for shape in col_shapes.iter() {
                                            shapes.push(base.offset(BoundingBox::new_array(
                                                shape.min, shape.max,
                                            )));
                                        }
                                    }
                                }
                                SubchunkBlocks::Heterogeneous(blocks) => {
                                    for ly in ly_start..=ly_end {
                                        let state = blocks[(ly << 8) | xz];
                                        if state == 0 {
                                            continue;
                                        }
                                        let y = sec_base_y + ly as i32;
                                        let base =
                                            BoundingBox::from_block_raw(&BlockPos::new(x, y, z));
                                        for shape in
                                            collision_shapes(state).unwrap_or_default().iter()
                                        {
                                            shapes.push(base.offset(BoundingBox::new_array(
                                                shape.min, shape.max,
                                            )));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    };

    let min_cx = min_x.div_euclid(16);
    let max_cx = max_x.div_euclid(16);
    let min_cz = min_z.div_euclid(16);
    let max_cz = max_z.div_euclid(16);
    if min_cx == max_cx && min_cz == max_cz {
        // Fast path (~99% of ticks): entire entity footprint fits inside a single chunk lock.
        let key = pumpkin_util::math::vector2::Vector2::new(min_cx, min_cz);
        let Some(chunk) = world.level.try_get_chunk(key).map(|c| c.value().clone()) else {
            return None;
        };
        if bottom <= top {
            let chunk = chunk.read().await;
            collect_region(&chunk, min_x, max_x, min_z, max_z);
        }
    } else {
        for cx in min_cx..=max_cx {
            for cz in min_cz..=max_cz {
                let key = pumpkin_util::math::vector2::Vector2::new(cx, cz);
                let Some(chunk) = world.level.try_get_chunk(key).map(|c| c.value().clone()) else {
                    return None;
                };
                if bottom <= top {
                    let chunk = chunk.read().await;
                    let x0 = min_x.max(cx * 16);
                    let x1 = max_x.min(cx * 16 + 15);
                    let z0 = min_z.max(cz * 16);
                    let z1 = max_z.min(cz * 16 + 15);
                    collect_region(&chunk, x0, x1, z0, z1);
                }
            }
        }
    }
    Some(resolve(start, motion, &size, shapes, can_step))
}

fn resolve(
    mut pos: Vector3<f64>,
    motion: Vector3<f64>,
    size: &EntityDimensions,
    shapes: &[BoundingBox],
    can_step: bool,
) -> (Vector3<f64>, bool, f64) {
    let body = |p: Vector3<f64>| BoundingBox::new_from_pos(p.x, p.y, p.z, size);
    let clear = |b: &BoundingBox| !shapes.iter().any(|s| s.intersects(b));
    let overlaps = |a: BoundingBox, b: &BoundingBox| {
        a.min.x < b.max.x && a.max.x > b.min.x && a.min.z < b.max.z && a.max.z > b.min.z
    };
    let initial = body(pos);
    let height = f64::from(size.height);
    let mut y = pos.y + motion.y;
    let mut grounded = false;
    let mut vy = motion.y;
    for s in shapes.iter().filter(|s| overlaps(initial, s)) {
        if motion.y <= 0. && s.max.y <= pos.y + 1e-7 && s.max.y >= y {
            y = s.max.y;
            grounded = true;
            vy = 0.;
        } else if motion.y > 0. && s.min.y >= initial.max.y && s.min.y <= y + height {
            y = s.min.y - height;
            vy = 0.;
        }
    }
    pos.y = y;
    for (dx, dz) in [(motion.x, 0.), (0., motion.z)] {
        if dx == 0. && dz == 0. {
            continue;
        }
        let mut next = Vector3::new(pos.x + dx, pos.y, pos.z + dz);
        let next_box = body(next);
        if clear(&next_box) {
            pos = next;
        } else if grounded && can_step {
            let step = shapes
                .iter()
                .filter(|s| s.intersects(&next_box))
                .map(|s| s.max.y)
                .fold(pos.y, f64::max);
            if step > y + 1.0 || !clear(&body(Vector3::new(pos.x, step, pos.z))) {
                continue;
            }
            next.y = step;
            if clear(&body(next)) {
                pos = next;
            }
        }
    }
    if grounded {
        let final_body = body(pos);
        grounded = shapes
            .iter()
            .any(|s| overlaps(final_body, s) && (s.max.y - pos.y).abs() < 1e-7);
    }
    (pos, grounded, vy)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn advance(
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
        shapes: &[BoundingBox],
    ) -> (Vector3<f64>, bool, f64) {
        resolve(
            Vector3::new(x, y, 0.5),
            Vector3::new(dx, dy, 0.),
            &EntityDimensions {
                width: 0.6,
                height: 1.95,
            },
            shapes,
            true,
        )
    }
    #[test]
    fn walks_off_edge_and_lands_on_slab() {
        let blocks = [
            BoundingBox::new_array([0., 0., 0.], [1., 1., 1.]),
            BoundingBox::new_array([1., -2., 0.], [2., -1.5, 1.]),
        ];
        assert!(!advance(1.25, 1., 0.1, -0.08, &blocks).1);
        let (p, ground, vy) = advance(1.5, 1., 0., -3.9, &blocks);
        assert_eq!((p.y, ground, vy), (-1.5, true, 0.));
    }
    #[test]
    fn climbs_one_step_but_not_a_wall() {
        let ground = BoundingBox::new_array([0., 0., 0.], [1., 1., 1.]);
        let step = BoundingBox::new_array([1., 0., 0.], [2., 2., 1.]);
        let wall = BoundingBox::new_array([1., 0., 0.], [2., 3., 1.]);
        assert_eq!(advance(0.65, 1., 0.1, -0.08, &[ground, step]).0.y, 2.);
        assert_eq!(advance(0.65, 1., 0.1, -0.08, &[ground, wall]).0.x, 0.65);
    }
    #[test]
    fn pickups_land_without_climbing_walls() {
        let floor = BoundingBox::new_array([-1., 0., 0.], [1., 1., 1.]);
        let obstacle = BoundingBox::new_array([1., 0., 0.], [2., 2., 1.]);
        for width in [0.25_f32, 0.5] {
            let size = EntityDimensions {
                width,
                height: width,
            };
            let (pos, grounded, vy) = resolve(
                Vector3::new(0.7, 1.1, 0.5),
                Vector3::new(0.3, -0.2, 0.),
                &size,
                &[floor, obstacle],
                false,
            );
            assert_eq!((pos.x, pos.y, grounded, vy), (0.7, 1., true, 0.));
        }
    }
}
