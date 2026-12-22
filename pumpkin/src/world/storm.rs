use super::{BlockFlags, World};
use crate::{
    block::fixtures::{dir, prop, state},
    entity::{mob, player::Player, shots},
};
use pumpkin_data::{block::Block, entity::EntityType};
use pumpkin_util::{
    Difficulty, GameMode,
    math::{position::BlockPos, vector2::Vector2},
};
use pumpkin_world::chunk::{ChunkBlocks, SubchunkBlocks, TickPriority};
use std::sync::{Arc, atomic::Ordering::Relaxed};
impl World {
    pub(super) async fn tick_storm(self: &Arc<Self>, tick: i64, players: &[Arc<Player>]) {
        if self.dimension_type.name().path != "overworld" || players.is_empty() {
            return;
        }
        let storm = {
            let weather = self.weather.lock().await;
            weather.raining && weather.thundering
        };
        if storm {
            let strikes = self
                .level
                .loaded_chunks
                .iter()
                .filter(|chunk| {
                    self.level.is_chunk_watched(chunk.key()) && rand::random::<u32>() % 100000 == 0
                })
                .map(|c| *c.key())
                .collect::<Vec<_>>();
            for chunk in strikes {
                let x = 16 * chunk.x + i32::from(rand::random::<u8>() % 16);
                let z = 16 * chunk.z + i32::from(rand::random::<u8>() % 16);
                let y = self.get_top_block(Vector2::new(x, z)).await;
                if !(-64..319).contains(&y) {
                    continue;
                }
                let origin = BlockPos::new(x, y, z);
                let target = self.exposed_rod(origin).await.unwrap_or(origin);
                shots::strike(self, target.up().to_f64(), true).await;
            }
        }
        let enabled = {
            let rules = self.gamerules.read().unwrap_or_else(|e| e.into_inner());
            rules.do_insomnia && rules.do_mob_spawning
        };
        let night = tick % 1200 == 0
            && enabled
            && !matches!(self.current_difficulty(), Difficulty::Peaceful)
            && (storm
                || (13000..23000)
                    .contains(&self.level_time.lock().await.time_of_day.rem_euclid(24000)));
        for player in players {
            if player.sleeping.load().is_some() {
                player.awake.store(0, Relaxed);
                continue;
            }
            if player.living_entity.health.load() <= 0.
                || !matches!(
                    player.gamemode.load(),
                    GameMode::Survival | GameMode::Adventure
                )
            {
                continue;
            }
            let awake = player.awake.load(Relaxed).saturating_add(1);
            player.awake.store(awake, Relaxed);
            if !night || awake < 72000 || rand::random::<u32>() % (awake as u32) < 71999 {
                continue;
            }
            let pos = player.living_entity.entity.block_pos.load();
            if pos.0.y < 63
                || pos.0.y > 285
                || self.get_top_block(Vector2::new(pos.0.x, pos.0.z)).await >= pos.0.y
            {
                continue;
            }
            if self.entities.read().await.values().any(|m| {
                m.get_entity().entity_type == EntityType::PHANTOM
                    && m.get_entity()
                        .pos
                        .load()
                        .squared_distance_to_vec(player.position())
                        < 4096.
            }) {
                continue;
            }
            let offset = || i32::from(rand::random::<u8>() % 21) - 10;
            let spawn = BlockPos(pos.0.add_raw(
                offset(),
                20 + i32::from(rand::random::<u8>() % 15),
                offset(),
            ));
            if self
                .level
                .try_get_chunk(spawn.chunk_and_chunk_relative_position().0)
                .is_some()
                && self.get_block_state(&spawn).await.is_ok_and(|s| s.air)
            {
                self.spawn_entity(mob::from_type(EntityType::PHANTOM, spawn.to_f64(), self).await)
                    .await;
            }
        }
    }
    // Only scan loaded sections on a strike. Drop chunk locks before checking sky access.
    async fn exposed_rod(&self, at: BlockPos) -> Option<BlockPos> {
        let center = at.chunk_and_chunk_relative_position().0;
        let chunks = self
            .level
            .loaded_chunks
            .iter()
            .filter(|c| (c.key().x - center.x).abs() <= 8 && (c.key().z - center.z).abs() <= 8)
            .map(|c| (*c.key(), c.value().clone()))
            .collect::<Vec<_>>();
        let ids = Block::LIGHTNING_ROD.states;
        let range = ids.first()?.id..=ids.last()?.id;
        // Minimum squared distance to the inclusive block coordinates of a section.
        // Skip whole chunks and sections outside the sphere before inspecting their blocks.
        let axis_distance = |point: i32, start: i32| {
            let delta = point - point.clamp(start, start + 15);
            delta * delta
        };
        let mut rods = vec![];
        for (key, chunk) in chunks {
            let horizontal = axis_distance(at.0.x, key.x * 16) + axis_distance(at.0.z, key.z * 16);
            if horizontal > 128 * 128 {
                continue;
            }
            let chunk = chunk.read().await;
            if let ChunkBlocks::Subchunks(sections) = &chunk.blocks {
                for (i, section) in sections.iter().enumerate() {
                    let y = i as i32 * 16 - 64;
                    if horizontal + axis_distance(at.0.y, y) > 128 * 128 {
                        continue;
                    }
                    let SubchunkBlocks::Heterogeneous(blocks) = section else {
                        continue;
                    };
                    for (j, id) in blocks.iter().enumerate() {
                        if !range.contains(id) {
                            continue;
                        }
                        let p = BlockPos::new(
                            key.x * 16 + (j & 15) as i32,
                            y + (j >> 8) as i32,
                            key.z * 16 + ((j >> 4) & 15) as i32,
                        );
                        let dist = p.to_f64().squared_distance_to_vec(at.to_f64());
                        if dist <= 16384. {
                            rods.push((dist, p));
                        }
                    }
                }
            }
        }
        rods.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        for (_, p) in rods {
            if self.get_top_block(Vector2::new(p.0.x, p.0.z)).await == p.0.y {
                return Some(p);
            }
        }
        None
    }
    pub(crate) async fn strike_ground(self: &Arc<Self>, at: BlockPos) -> Option<BlockPos> {
        for p in [at, at.down()] {
            let Ok((b, s)) = self.get_block_and_block_state(&p).await else {
                continue;
            };
            if b.name == "lightning_rod" {
                if prop(&b, s.id, "powered") != "true"
                    && self
                        .replace_block_state(
                            &p,
                            s.id,
                            state(&b, s.id, &[("powered", "true")]),
                            BlockFlags::NOTIFY_ALL,
                        )
                        .await
                {
                    self.schedule_block_tick(&b, p, 8, TickPriority::Normal)
                        .await;
                }
                let facing = dir(&prop(&b, s.id, "facing"));
                return Some(p.offset(facing.opposite().to_offset()));
            }
        }
        if self
            .gamerules
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .do_fire_tick
            && matches!(
                self.current_difficulty(),
                Difficulty::Normal | Difficulty::Hard
            )
            && self
                .get_block_state(&at.down())
                .await
                .is_ok_and(|s| s.is_solid)
        {
            self.replace_block_state(
                &at,
                Block::AIR.default_state_id,
                Block::FIRE.default_state_id,
                BlockFlags::NOTIFY_ALL,
            )
            .await;
        }
        None
    }
}
