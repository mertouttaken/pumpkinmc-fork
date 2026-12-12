use pumpkin_protocol::client::play::CUpdateEntityPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_util::math::{
    boundingbox::{BoundingBox, EntityDimensions},
    position::BlockPos,
};
use pumpkin_world::{
    block::registry::get_block_collision_shapes, coordinates::ChunkRelativeBlockCoordinates,
};
use std::sync::atomic::Ordering;

use crate::entity::{Entity, living::LivingEntity};

#[derive(Default)]
pub struct Navigator {
    current_goal: Option<NavigatorGoal>,
    vertical_speed: f64,
    drift: [f64; 2],
}

pub struct NavigatorGoal {
    pub current_progress: Vector3<f64>,
    pub destination: Vector3<f64>,
    pub speed: f64,
}

impl Navigator {
    pub fn set_progress(&mut self, goal: NavigatorGoal) {
        self.current_goal = Some(goal);
    }

    pub fn cancel(&mut self) {
        self.current_goal = None;
    }

    pub async fn tick(&mut self, living: &LivingEntity) {
        let entity = &living.entity;
        if !crate::entity::mob::walks(entity.entity_type) {
            return;
        }
        living.last_pos.store(entity.pos.load());
        self.move_body(entity, 0.08, true).await;
    }

    pub(crate) async fn move_body(&mut self, entity: &Entity, gravity: f64, can_step: bool) {
        let start = entity.pos.load();
        let started_grounded = entity.on_ground.load(Ordering::Relaxed);
        let mut motion = entity.velocity.swap(Vector3::new(0., 0., 0.));
        if motion.x != 0. || motion.z != 0. {
            self.drift = [motion.x, motion.z];
        }
        motion.x = self.drift[0];
        motion.z = self.drift[1];
        motion.y = if motion.y > 0. {
            motion.y.min(1.)
        } else {
            ((self.vertical_speed + motion.y - gravity) * 0.98).max(-3.92)
        };
        // TargetGoal renews the goal every tick. Apply gravity even without a target.
        if let Some(goal) = self.current_goal.take() {
            let x = goal.destination.x - start.x;
            let z = goal.destination.z - start.z;
            let distance = x.hypot(z);
            if distance > 1.0 && motion.y <= 0.0 {
                let steering = if started_grounded {
                    goal.speed
                } else {
                    goal.speed * 0.2
                };
                let speed = steering.min(distance - 1.0) / distance;
                motion.x += x * speed;
                motion.z += z * speed;
            }
        }
        motion.x = motion.x.clamp(-1., 1.);
        motion.z = motion.z.clamp(-1., 1.);
        let size = entity.bounding_box_size.load();
        let radius = f64::from(size.width) * 0.5;
        let end = start + motion;
        let world = entity.world.read().await.clone();
        let mut shapes = Vec::new();
        // Include tall shapes below the feet and headroom for a one-block step.
        let bottom = (start.y.min(end.y).floor() as i32 - 1).max(-64);
        let top = ((start.y + 1. + f64::from(size.height)).floor() as i32).min(319);
        for x in (start.x.min(end.x) - radius).floor() as i32
            ..=(start.x.max(end.x) + radius).floor() as i32
        {
            for z in (start.z.min(end.z) - radius).floor() as i32
                ..=(start.z.max(end.z) + radius).floor() as i32
            {
                let (key, relative) = BlockPos::new(x, 0, z).chunk_and_chunk_relative_position();
                let Some(chunk) = world.level.try_get_chunk(key).map(|c| c.value().clone()) else {
                    return;
                };
                let chunk = chunk.read().await;
                for y in bottom..=top {
                    let at = ChunkRelativeBlockCoordinates::from(Vector3::new(
                        relative.x, y, relative.z,
                    ));
                    if let Some(state) = chunk.blocks.get_block(at) {
                        if state == 0 {
                            continue;
                        }
                        let base = BoundingBox::from_block_raw(&BlockPos::new(x, y, z));
                        for shape in get_block_collision_shapes(state).unwrap_or_default() {
                            shapes.push(base.offset(BoundingBox::new_array(shape.min, shape.max)));
                        }
                    }
                }
            }
        }
        let (pos, grounded, vy) = resolve(start, motion, &size, &shapes, can_step);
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
        world
            .broadcast_packet_all(&CUpdateEntityPos::new(
                entity.entity_id.into(),
                Vector3::new(
                    delta(start.x, pos.x),
                    delta(start.y, pos.y),
                    delta(start.z, pos.z),
                ),
                grounded,
            ))
            .await;
    }
}

fn resolve(
    mut pos: Vector3<f64>,
    motion: Vector3<f64>,
    size: &EntityDimensions,
    shapes: &[BoundingBox],
    can_step: bool,
) -> (Vector3<f64>, bool, f64) {
    let body = |p: Vector3<f64>| BoundingBox::new_from_pos(p.x, p.y, p.z, size);
    let clear = |p| !shapes.iter().any(|s| s.intersects(&body(p)));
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
        if !clear(next) && grounded && can_step {
            let obstacle = body(next);
            let step = shapes
                .iter()
                .filter(|s| s.intersects(&obstacle))
                .map(|s| s.max.y)
                .fold(pos.y, f64::max);
            if step > y + 1.0 || !clear(Vector3::new(pos.x, step, pos.z)) {
                continue;
            }
            next.y = step;
        }
        if clear(next) {
            pos = next;
        }
    }
    grounded = grounded
        && shapes
            .iter()
            .any(|s| overlaps(body(pos), s) && (s.max.y - pos.y).abs() < 1e-7);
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
