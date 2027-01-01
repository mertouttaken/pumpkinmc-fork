use pumpkin_protocol::client::play::{
    CInitializeWorldBorder, CSetBorderCenter, CSetBorderLerpSize, CSetBorderSize,
    CSetBorderWarningDelay, CSetBorderWarningDistance,
};

use crate::net::Client;

use super::World;
use std::time::Instant;

#[derive(Clone)]
pub struct Worldborder {
    pub center_x: f64,
    pub center_z: f64,
    pub old_diameter: f64,
    pub new_diameter: f64,
    pub speed: i64,
    started: Instant,
    pub portal_teleport_boundary: i32,
    pub warning_blocks: i32,
    pub warning_time: i32,
    pub damage_per_block: f32,
    pub buffer: f32,
}

impl Worldborder {
    #[must_use]
    pub fn new(
        x: f64,
        z: f64,
        diameter: f64,
        speed: i64,
        warning_blocks: i32,
        warning_time: i32,
    ) -> Self {
        Self {
            center_x: x,
            center_z: z,
            old_diameter: diameter,
            new_diameter: diameter,
            speed,
            started: Instant::now(),
            portal_teleport_boundary: 29_999_984,
            warning_blocks,
            warning_time,
            damage_per_block: 0.0,
            buffer: 0.0,
        }
    }

    pub(super) fn from_level(info: &pumpkin_world::world_info::LevelData) -> Self {
        let mut border = Self::new(
            info.border_center_x,
            info.border_center_z,
            info.border_size,
            info.border_size_lerp_time.max(0),
            info.border_warning_blocks as i32,
            info.border_warning_time as i32,
        );
        if border.speed > 0 {
            border.new_diameter = info.border_size_lerp_target;
        }
        border.buffer = info.border_safe_zone as f32;
        border.damage_per_block = info.border_damage_per_block as f32;
        border
    }

    pub(super) fn save(&self, info: &mut pumpkin_world::world_info::LevelData) {
        let (size, remaining) = self.snapshot(Instant::now());
        info.border_center_x = self.center_x;
        info.border_center_z = self.center_z;
        info.border_size = size;
        info.border_size_lerp_target = self.new_diameter;
        info.border_size_lerp_time = remaining;
        info.border_warning_blocks = f64::from(self.warning_blocks);
        info.border_warning_time = f64::from(self.warning_time);
        info.border_safe_zone = f64::from(self.buffer);
        info.border_damage_per_block = f64::from(self.damage_per_block);
    }

    fn snapshot(&self, now: Instant) -> (f64, i64) {
        let elapsed = now.duration_since(self.started).as_millis() as i64;
        if elapsed >= self.speed {
            return (self.new_diameter, 0);
        }
        let fraction = elapsed as f64 / self.speed as f64;
        (
            self.old_diameter + (self.new_diameter - self.old_diameter) * fraction,
            self.speed - elapsed,
        )
    }

    pub fn current_diameter(&self) -> f64 {
        self.snapshot(Instant::now()).0
    }

    pub fn contains_block(&self, pos: &pumpkin_util::math::position::BlockPos) -> bool {
        let half = (self.current_diameter() * 0.5).min(f64::from(self.portal_teleport_boundary));
        let x = f64::from(pos.0.x);
        let z = f64::from(pos.0.z);
        x >= (self.center_x - half).floor()
            && x < (self.center_x + half).ceil()
            && z >= (self.center_z - half).floor()
            && z < (self.center_z + half).ceil()
    }

    pub async fn init_client(&self, client: &Client) {
        let (diameter, remaining) = self.snapshot(Instant::now());
        client
            .enqueue_packet(&CInitializeWorldBorder::new(
                self.center_x,
                self.center_z,
                diameter,
                self.new_diameter,
                remaining.into(),
                self.portal_teleport_boundary.into(),
                self.warning_blocks.into(),
                self.warning_time.into(),
            ))
            .await;
    }

    pub async fn set_center(&mut self, world: &World, x: f64, z: f64) {
        self.center_x = x;
        self.center_z = z;

        world
            .broadcast_packet_all(&CSetBorderCenter::new(self.center_x, self.center_z))
            .await;
    }

    pub async fn set_diameter(&mut self, world: &World, diameter: f64, speed: Option<i64>) {
        let now = Instant::now();
        self.old_diameter = self.snapshot(now).0;
        self.started = now;
        self.speed = speed.unwrap_or(0).max(0);
        self.new_diameter = diameter;

        match speed.filter(|ms| *ms > 0) {
            Some(speed) => {
                world
                    .broadcast_packet_all(&CSetBorderLerpSize::new(
                        self.old_diameter,
                        self.new_diameter,
                        speed.into(),
                    ))
                    .await;
            }
            None => {
                world
                    .broadcast_packet_all(&CSetBorderSize::new(self.new_diameter))
                    .await;
            }
        }
    }

    pub async fn add_diameter(&mut self, world: &World, offset: f64, speed: Option<i64>) {
        self.set_diameter(world, self.current_diameter() + offset, speed)
            .await;
    }

    pub async fn set_warning_delay(&mut self, world: &World, delay: i32) {
        self.warning_time = delay;

        world
            .broadcast_packet_all(&CSetBorderWarningDelay::new(self.warning_time.into()))
            .await;
    }

    pub async fn set_warning_distance(&mut self, world: &World, distance: i32) {
        self.warning_blocks = distance;

        world
            .broadcast_packet_all(&CSetBorderWarningDistance::new(self.warning_blocks.into()))
            .await;
    }
}

#[test]
fn border_rejoin_uses_current_size_and_remaining_milliseconds() {
    use std::time::Duration;
    let mut border = Worldborder::new(0.0, 0.0, 50.0, 60000, 5, 15);
    border.new_diameter = 10.0;
    assert_eq!(
        border.snapshot(border.started + Duration::from_secs(15)),
        (40.0, 45000)
    );
    assert_eq!(
        border.snapshot(border.started + Duration::from_secs(61)),
        (10.0, 0)
    );
    border.speed = 0;
    assert_eq!(border.snapshot(border.started), (10.0, 0));
}
