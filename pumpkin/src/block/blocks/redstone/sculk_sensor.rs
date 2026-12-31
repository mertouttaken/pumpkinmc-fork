use std::sync::{Arc, atomic::Ordering::Relaxed};

use async_trait::async_trait;
use pumpkin_data::{
    block::{Block, BlockState},
    sound::{Sound, SoundCategory},
};
use pumpkin_util::math::{position::BlockPos, vector3::Vector3};
use pumpkin_world::{block::BlockDirection, chunk::TickPriority};

use crate::{
    block::{
        fixtures::{dir as parse_dir, prop, state},
        pumpkin_block::{BlockMetadata, PumpkinBlock},
        registry::BlockRegistry,
    },
    world::{BlockFlags, World},
};

use super::get_redstone_power;

pub struct SculkSensorBlock(pub &'static str);

impl BlockMetadata for SculkSensorBlock {
    fn namespace(&self) -> &'static str {
        "minecraft"
    }

    fn id(&self) -> &'static str {
        self.0
    }
}

pub fn register_sculk_sensors(registry: &mut BlockRegistry) {
    registry.register(SculkSensorBlock("sculk_sensor"));
    registry.register(SculkSensorBlock("calibrated_sculk_sensor"));
}

async fn is_wool_occluded(world: &World, a: Vector3<f64>, b: Vector3<f64>) -> bool {
    let delta = b.sub(&a);
    let steps = (delta.length() * 2.0).ceil().max(1.0) as usize;
    for i in 1..steps {
        let t = i as f64 / steps as f64;
        let p = BlockPos::floored(a.x + delta.x * t, a.y + delta.y * t, a.z + delta.z * t);
        if let Some(sid) = crate::entity::ai::path::loaded_state(world, p).await
            && sid != 0
            && pumpkin_world::block::registry::get_block_by_state_id(sid)
                .is_some_and(|blk| blk.name.ends_with("_wool") || blk.name.ends_with("_carpet"))
        {
            return true;
        }
    }
    false
}

/// Returns vibration frequency (1..=15) and distance if a nearby non-sneaking entity produces a vibration.
async fn detect_vibration(
    world: &World,
    sensor_pos: &BlockPos,
    radius: f64,
    filter_freq: Option<u8>,
) -> Option<u8> {
    let center = Vector3::new(
        f64::from(sensor_pos.0.x) + 0.5,
        f64::from(sensor_pos.0.y) + 0.5,
        f64::from(sensor_pos.0.z) + 0.5,
    );
    let radius_sq = radius * radius;

    // Filter candidates by distance and atomic flags under the read guard before cloning/awaiting.
    let player_candidates: Vec<(Vector3<f64>, f64)> = {
        let players = world.players.read().await;
        players
            .values()
            .filter_map(|player| {
                if player.gamemode.load() == pumpkin_util::GameMode::Spectator {
                    return None;
                }
                let pe = &player.living_entity.entity;
                let p_pos = player.position();
                let dist_sq = center.squared_distance_to_vec(p_pos);
                if dist_sq > radius_sq || pe.sneaking.load(Relaxed) {
                    return None;
                }
                let vel = pe.velocity.load();
                let airborne = !pe.on_ground.load(Relaxed);
                let moving = vel.x.hypot(vel.z) > 0.03 || airborne || pe.sprinting.load(Relaxed);
                if !moving {
                    return None;
                }
                let freq: u8 = if pe.fall_flying.load(Relaxed) {
                    4
                } else if airborne {
                    5
                } else {
                    1
                };
                if filter_freq.is_some_and(|f| f != 0 && f != freq) {
                    return None;
                }
                Some((p_pos, dist_sq))
            })
            .collect()
    };
    for (p_pos, dist_sq) in player_candidates {
        if is_wool_occluded(world, center, p_pos.add_raw(0.0, 0.5, 0.0)).await {
            continue;
        }
        let dist = dist_sq.sqrt();
        let strength = (15.0 - (dist / radius) * 14.0).round().clamp(1.0, 15.0) as u8;
        return Some(strength);
    }

    if filter_freq.is_some_and(|f| f != 0 && f != 1) {
        return None;
    }
    let entity_candidates: Vec<(Vector3<f64>, f64)> = {
        let entities = world.entities.read().await;
        entities
            .values()
            .filter_map(|ent| {
                if ent.get_living_entity().is_none() {
                    return None;
                }
                let e = ent.get_entity();
                let e_pos = e.pos.load();
                let dist_sq = center.squared_distance_to_vec(e_pos);
                if dist_sq > radius_sq {
                    return None;
                }
                let vel = e.velocity.load();
                if vel.x.hypot(vel.z) <= 0.04 && e.on_ground.load(Relaxed) {
                    return None;
                }
                Some((e_pos, dist_sq))
            })
            .collect()
    };
    for (e_pos, dist_sq) in entity_candidates {
        if is_wool_occluded(world, center, e_pos.add_raw(0.0, 0.5, 0.0)).await {
            continue;
        }
        let dist = dist_sq.sqrt();
        let strength = (15.0 - (dist / radius) * 14.0).round().clamp(1.0, 15.0) as u8;
        return Some(strength);
    }

    None
}

#[async_trait]
impl PumpkinBlock for SculkSensorBlock {
    async fn placed(
        &self,
        world: &Arc<World>,
        block: &Block,
        _state_id: u16,
        pos: &BlockPos,
        _old_state_id: u16,
        _notify: bool,
    ) {
        world
            .schedule_block_tick(block, *pos, 5, TickPriority::Low)
            .await;
    }

    async fn on_scheduled_tick(&self, world: &Arc<World>, block: &Block, pos: &BlockPos) {
        if !pumpkin_config::advanced_config()
            .redstone
            .sculk_sensor_enabled
        {
            return;
        }
        let Ok((cur_block, cur_state)) = world.get_block_and_block_state(pos).await else {
            return;
        };
        if cur_block.id != block.id {
            return;
        }
        let calibrated = self.0 == "calibrated_sculk_sensor";
        let phase = prop(&cur_block, cur_state.id, "sculk_sensor_phase");

        match phase {
            "active" => {
                let next = state(
                    &cur_block,
                    cur_state.id,
                    &[("sculk_sensor_phase", "cooldown"), ("power", "0")],
                );
                world
                    .set_block_state(pos, next, BlockFlags::NOTIFY_ALL)
                    .await;
                world
                    .play_block_sound(
                        Sound::BlockSculkSensorClickingStop,
                        SoundCategory::Blocks,
                        *pos,
                    )
                    .await;
                world.update_comparators(pos).await;
                world
                    .schedule_block_tick(block, *pos, 10, TickPriority::Normal)
                    .await;
            }
            "cooldown" => {
                let next = state(
                    &cur_block,
                    cur_state.id,
                    &[("sculk_sensor_phase", "inactive"), ("power", "0")],
                );
                world
                    .set_block_state(pos, next, BlockFlags::NOTIFY_LISTENERS)
                    .await;
                world
                    .schedule_block_tick(block, *pos, 5, TickPriority::Low)
                    .await;
            }
            _ => {
                // Inactive: poll for nearby vibrations.
                let radius = if calibrated { 16.0 } else { 8.0 };
                let filter_freq = if calibrated {
                    let facing = parse_dir(&prop(&cur_block, cur_state.id, "facing"));
                    let back = pos.offset(facing.opposite().to_offset());
                    if let Some(sid) = crate::entity::ai::path::loaded_state(world, back).await
                        && let (Some(b), Some(s)) = (
                            pumpkin_world::block::registry::get_block_by_state_id(sid),
                            pumpkin_world::block::registry::get_state_by_state_id(sid),
                        )
                    {
                        Some(get_redstone_power(&b, &s, world, back, &facing.opposite()).await)
                    } else {
                        Some(0)
                    }
                } else {
                    None
                };

                if let Some(strength) = detect_vibration(world, pos, radius, filter_freq).await {
                    let next = state(
                        &cur_block,
                        cur_state.id,
                        &[
                            ("sculk_sensor_phase", "active"),
                            ("power", &strength.to_string()),
                        ],
                    );
                    world
                        .set_block_state(pos, next, BlockFlags::NOTIFY_ALL)
                        .await;
                    world
                        .play_block_sound(
                            Sound::BlockSculkSensorClicking,
                            SoundCategory::Blocks,
                            *pos,
                        )
                        .await;
                    world.update_comparators(pos).await;
                    let active_ticks = if calibrated { 10 } else { 30 };
                    world
                        .schedule_block_tick(block, *pos, active_ticks, TickPriority::Normal)
                        .await;
                } else {
                    world
                        .schedule_block_tick(block, *pos, 5, TickPriority::Low)
                        .await;
                }
            }
        }
    }

    fn can_emit_redstone_power(&self) -> bool {
        true
    }

    async fn get_weak_redstone_power(
        &self,
        block: &Block,
        _world: &World,
        _pos: &BlockPos,
        state: &BlockState,
        _direction: &BlockDirection,
    ) -> u8 {
        if !pumpkin_config::advanced_config()
            .redstone
            .sculk_sensor_enabled
        {
            return 0;
        }
        prop(block, state.id, "power").parse::<u8>().unwrap_or(0)
    }

    async fn emits_redstone_power(
        &self,
        _block: &Block,
        _state: &BlockState,
        _direction: &BlockDirection,
    ) -> bool {
        true
    }
}
