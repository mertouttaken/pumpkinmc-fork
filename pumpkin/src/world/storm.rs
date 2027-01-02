use super::{BlockFlags, World};
use crate::{
    block::fixtures::{dir, prop, state},
    entity::{player::Player, shots},
};
use pumpkin_data::block::Block;
use pumpkin_util::{
    Difficulty,
    math::{position::BlockPos, vector2::Vector2},
};
use pumpkin_world::chunk::{ChunkBlocks, SubchunkBlocks, TickPriority};
use std::sync::Arc;
impl World {
    pub(super) async fn tick_storm(self: &Arc<Self>, players: &[Arc<Player>]) {
        if self.dimension_type.name().path != "overworld" || players.is_empty() {
            return;
        }
        let (rain, storm) = {
            let weather = self.weather.lock().await;
            (weather.raining, weather.raining && weather.thundering)
        };
        let layers = self
            .gamerules
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .snow_accumulation_height
            .clamp(0, 8);
        if rain && layers > 0 {
            let samples: Vec<_> = self
                .level
                .loaded_chunks
                .iter()
                .filter(|chunk| {
                    rand::random::<u8>() % 16 == 0 && self.level.is_chunk_watched(chunk.key())
                })
                .map(|c| *c.key())
                .collect();
            for chunk in samples {
                self.snow_column(chunk, layers).await;
            }
        }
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
                if !self.rains_at(target.up()).await {
                    continue;
                }
                shots::strike(self, target.up().to_f64(), true).await;
            }
        }
    }

    async fn snow_column(self: &Arc<Self>, chunk: Vector2<i32>, cap: i32) {
        let x = chunk.x * 16 + i32::from(rand::random::<u8>() & 15);
        let z = chunk.z * 16 + i32::from(rand::random::<u8>() & 15);
        let Some(y) = self.loaded_top_block(Vector2::new(x, z)).await else {
            return;
        };
        if !self.valid_height(y) {
            return;
        }
        let top = BlockPos::new(x, y, z);
        let Some(id) = crate::entity::ai::path::loaded_state(self, top).await else {
            return;
        };
        let Some(block) = Block::from_state_id(id) else {
            return;
        };
        let (at, old, next) = if block.id == Block::SNOW.id {
            let Ok(n) = prop(&block, id, "layers").parse::<i32>() else {
                return;
            };
            if n >= cap {
                return;
            }
            (
                top,
                id,
                state(&block, id, &[("layers", &(n + 1).to_string())]),
            )
        } else {
            if !self.valid_height(y + 1)
                || matches!(
                    block.name,
                    "ice" | "packed_ice" | "barrier" | "honey_block" | "soul_sand"
                )
            {
                return;
            }
            let Ok(surface) = self.get_state_by_id(id) else {
                return;
            };
            if !surface.is_solid && !block.name.ends_with("_leaves") {
                return;
            }
            let Some(air) = crate::entity::ai::path::loaded_state(self, top.up()).await else {
                return;
            };
            if !self.get_state_by_id(air).is_ok_and(|s| s.air) {
                return;
            }
            (top.up(), air, Block::SNOW.default_state_id)
        };
        let Some(biome) = self
            .section_biome_id(chunk, ((at.0.y + 64) / 16) as usize, at)
            .await
        else {
            return;
        };
        if pumpkin_registry::SYNCED_REGISTRIES.biome_snows(biome) != Some(true)
            || crate::block::blocks::frosted_ice::block_light_at_least(self, at, 10).await
        {
            return;
        }
        if self
            .replace_block_state(&at, old, next, BlockFlags::NOTIFY_ALL)
            .await
            && at != top
            && prop(&block, id, "snowy") == "false"
        {
            let snowy = state(&block, id, &[("snowy", "true")]);
            self.replace_block_state(&top, id, snowy, BlockFlags::NOTIFY_ALL)
                .await;
        }
    }

    pub(crate) async fn section_biome_id(
        &self,
        chunk: Vector2<i32>,
        section: usize,
        pos: BlockPos,
    ) -> Option<i32> {
        if let Some(id) = self
            .admin
            .read()
            .await
            .chunk_biomes
            .get(&chunk)
            .and_then(|ids| ids.get(section))
            .copied()
        {
            return Some(id);
        }
        // Never generate a missing chunk for a weather or spawn query.
        let loaded = self.level.try_get_chunk(chunk)?.value().clone();
        let data = loaded.try_read().ok()?;
        let cell = ((pos.0.y.clamp(-64, 319) + 64) / 4 * 16
            + (pos.0.z & 15) / 4 * 4
            + (pos.0.x & 15) / 4) as usize;
        let g = &data.generation;
        let name = g
            .cells
            .get(cell)
            .and_then(|&id| g.palette.get(id as usize))
            .or_else(|| data.generated_biomes.get(section))?;
        pumpkin_registry::SYNCED_REGISTRIES.biome_id(name)
    }

    pub(crate) async fn biome_name_at(&self, pos: BlockPos) -> &'static str {
        let (chunk, _) = pos.chunk_and_chunk_relative_position();
        let section = (pos.0.y.clamp(-64, 319).div_euclid(16) + 4) as usize;
        let biome_id = self.section_biome_id(chunk, section, pos).await;
        biome_id
            .and_then(|id| pumpkin_registry::SYNCED_REGISTRIES.biome_name(id))
            .map(|name| name.strip_prefix("minecraft:").unwrap_or(name))
            .unwrap_or("plains")
    }

    pub(crate) async fn moon_brightness(&self) -> f32 {
        const MOON: [f32; 8] = [1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5, 0.75];
        let day_time = self.level_time.lock().await.time_of_day;
        MOON[day_time.div_euclid(24_000).rem_euclid(8) as usize]
    }

    /// Vanilla 1.21.4 regional difficulty special multiplier (`0.0..=1.0`) derived
    /// from difficulty, world day time, moon phase and per-chunk `InhabitedTime`.
    pub(crate) async fn regional_difficulty_at(
        &self,
        pos: pumpkin_util::math::vector3::Vector3<f64>,
    ) -> (Difficulty, f32) {
        let difficulty = self.current_difficulty();
        let diff_id = match difficulty {
            Difficulty::Peaceful => return (difficulty, 0.0),
            Difficulty::Easy => 1.0_f32,
            Difficulty::Normal => 2.0_f32,
            Difficulty::Hard => 3.0_f32,
        };
        let inhabited = {
            let chunk_key = Vector2::new(pos.x.floor() as i32 >> 4, pos.z.floor() as i32 >> 4);
            if let Some(chunk) = self
                .level
                .try_get_chunk(chunk_key)
                .map(|c| c.value().clone())
            {
                chunk
                    .read()
                    .await
                    .inhabited_time
                    .load(std::sync::atomic::Ordering::Relaxed)
                    .max(0)
            } else {
                0
            }
        };
        let day_time = self.level_time.lock().await.time_of_day;
        const MOON: [f32; 8] = [1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5, 0.75];
        let moon = MOON[day_time.div_euclid(24_000).rem_euclid(8) as usize];
        let day_factor = ((day_time as f32 - 72_000.0) / 1_440_000.0).clamp(0.0, 1.0) * 0.25;
        let mut bonus = (inhabited as f32 / 3_600_000.0).clamp(0.0, 1.0)
            * if matches!(difficulty, Difficulty::Hard) {
                1.0
            } else {
                0.75
            };
        bonus += (moon * 0.25).min(day_factor);
        if matches!(difficulty, Difficulty::Easy) {
            bonus *= 0.5;
        }
        let effective = diff_id * (0.75 + day_factor + bonus);
        let special = if effective < 2.0 {
            0.0
        } else if effective > 4.0 {
            1.0
        } else {
            (effective - 2.0) / 2.0
        };
        (difficulty, special)
    }

    pub(crate) async fn rains_at(&self, pos: BlockPos) -> bool {
        if !(-64..=320).contains(&pos.0.y) {
            return false;
        }
        let (chunk, _) = pos.chunk_and_chunk_relative_position();
        let section = (pos.0.y.clamp(-64, 319).div_euclid(16) + 4) as usize;
        let biome_id = self.section_biome_id(chunk, section, pos).await;
        biome_id.map_or(true, |id| {
            pumpkin_registry::SYNCED_REGISTRIES
                .biome_rains(id)
                .unwrap_or(true)
        })
    }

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
            if self.get_top_block(Vector2::new(p.0.x, p.0.z)).await == p.0.y
                && self.rains_at(p.up()).await
            {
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
        if pumpkin_config::advanced_config()
            .gameplay
            .lightning_fire_enabled
            && self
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
