use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use pumpkin_data::entity::EffectType as Effect;
use pumpkin_util::math::position::BlockPos;
use serde::{Deserialize, Serialize};

use crate::{entity::player::Player, world::World};

const FILE: &str = "pumpkin-beacons-v1.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveBeacon {
    pub primary: i32,
    pub secondary: Option<i32>,
}

#[derive(Serialize, Deserialize)]
struct PersistedBeacon {
    x: i32,
    y: i32,
    z: i32,
    primary: i32,
    secondary: Option<i32>,
}

#[derive(Default)]
pub struct BeaconStore {
    pub entries: HashMap<BlockPos, ActiveBeacon>,
    failed: bool,
}

impl BeaconStore {
    #[must_use]
    pub fn failed() -> Self {
        Self {
            failed: true,
            ..Self::default()
        }
    }

    fn path(world_path: &Path) -> PathBuf {
        world_path.join(FILE)
    }

    pub fn load(world_path: &Path) -> io::Result<Self> {
        let path = Self::path(world_path);
        let raw = match fs::read_to_string(&path) {
            Ok(data) => data,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(err) => return Err(err),
        };
        let list: Vec<PersistedBeacon> = serde_json::from_str(&raw)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        let mut entries = HashMap::with_capacity(list.len());
        for item in list {
            entries.insert(
                BlockPos::new(item.x, item.y, item.z),
                ActiveBeacon {
                    primary: item.primary,
                    secondary: item.secondary,
                },
            );
        }
        Ok(Self {
            entries,
            failed: false,
        })
    }

    pub fn save(&self, world_path: &Path) -> io::Result<()> {
        if self.failed {
            return Err(io::Error::other(
                "Refusing to overwrite unreadable beacon state",
            ));
        }
        fs::create_dir_all(world_path)?;
        let list: Vec<PersistedBeacon> = self
            .entries
            .iter()
            .map(|(pos, cfg)| PersistedBeacon {
                x: pos.0.x,
                y: pos.0.y,
                z: pos.0.z,
                primary: cfg.primary,
                secondary: cfg.secondary,
            })
            .collect();
        let data = serde_json::to_vec_pretty(&list).map_err(io::Error::other)?;
        let path = Self::path(world_path);
        pumpkin_world::data::write_bytes_atomic(&path, &data)
    }
}

pub fn primary_effect(id: i32) -> Option<(Effect, i16)> {
    [
        (Effect::Speed, 1),
        (Effect::Haste, 1),
        (Effect::JumpBoost, 2),
        (Effect::Resistance, 2),
        (Effect::Strength, 3),
    ]
    .into_iter()
    .find(|(effect, _)| *effect as i32 == id)
}

impl World {
    pub fn get_beacon(&self, pos: &BlockPos) -> Option<ActiveBeacon> {
        self.beacons
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .entries
            .get(pos)
            .copied()
    }

    pub fn set_beacon(&self, pos: BlockPos, primary: i32, secondary: Option<i32>) {
        let world_path = pumpkin_config::BASIC_CONFIG.get_world_path();
        let mut store = self.beacons.write().unwrap_or_else(|e| e.into_inner());
        store
            .entries
            .insert(pos, ActiveBeacon { primary, secondary });
        if let Err(err) = store.save(&world_path) {
            log::error!("Failed to save beacon state: {err}");
        }
    }

    pub fn remove_beacon(&self, pos: &BlockPos) {
        let mut store = self.beacons.write().unwrap_or_else(|e| e.into_inner());
        if store.entries.remove(pos).is_some() {
            let world_path = pumpkin_config::BASIC_CONFIG.get_world_path();
            if let Err(err) = store.save(&world_path) {
                log::error!("Failed to save beacon state after removal: {err}");
            }
        }
    }

    pub async fn beacon_pyramid_level(&self, pos: BlockPos) -> i16 {
        use pumpkin_data::block::Block;
        use pumpkin_util::math::vector2::Vector2;
        use pumpkin_world::{
            block::registry::get_block_id_by_state_id, coordinates::ChunkRelativeBlockCoordinates,
        };
        #[inline]
        const fn is_pyramid_base(id: u16) -> bool {
            id == Block::IRON_BLOCK.id
                || id == Block::GOLD_BLOCK.id
                || id == Block::EMERALD_BLOCK.id
                || id == Block::DIAMOND_BLOCK.id
                || id == Block::NETHERITE_BLOCK.id
        }
        if crate::entity::ai::path::loaded_state(self, pos)
            .await
            .and_then(get_block_id_by_state_id)
            != Some(Block::BEACON.id)
        {
            return 0;
        }
        let cx0 = (pos.0.x - 4) >> 4;
        let cx1 = (pos.0.x + 4) >> 4;
        let cz0 = (pos.0.z - 4) >> 4;
        let cz1 = (pos.0.z + 4) >> 4;
        // Sample the 9x9x4 pyramid footprint using at most 1-4 non-loading chunk locks.
        let mut grid = [false; 4 * 9 * 9];
        for cx in cx0..=cx1 {
            for cz in cz0..=cz1 {
                let Some(chunk) = self
                    .level
                    .try_get_chunk(Vector2::new(cx, cz))
                    .map(|c| c.value().clone())
                else {
                    continue;
                };
                let guard = chunk.read().await;
                let x0 = (pos.0.x - 4).max(cx * 16);
                let x1 = (pos.0.x + 4).min(cx * 16 + 15);
                let z0 = (pos.0.z - 4).max(cz * 16);
                let z1 = (pos.0.z + 4).min(cz * 16 + 15);
                for layer in 1..=4i32 {
                    let y = pos.0.y - layer;
                    if !(-64..320).contains(&y) {
                        continue;
                    }
                    let lx0 = x0.max(pos.0.x - layer);
                    let lx1 = x1.min(pos.0.x + layer);
                    let lz0 = z0.max(pos.0.z - layer);
                    let lz1 = z1.min(pos.0.z + layer);
                    for x in lx0..=lx1 {
                        for z in lz0..=lz1 {
                            if let Some(sid) =
                                guard.blocks.get_block(ChunkRelativeBlockCoordinates::from(
                                    pumpkin_util::math::vector3::Vector3::new(x & 15, y, z & 15),
                                ))
                                && sid != 0
                                && get_block_id_by_state_id(sid).is_some_and(is_pyramid_base)
                            {
                                let idx = ((layer - 1) as usize) * 81
                                    + ((x - (pos.0.x - 4)) as usize) * 9
                                    + ((z - (pos.0.z - 4)) as usize);
                                grid[idx] = true;
                            }
                        }
                    }
                }
            }
        }
        for layer in 1..=4i32 {
            let base = ((layer - 1) as usize) * 81;
            for dx in -layer..=layer {
                let gx = (dx + 4) as usize;
                for dz in -layer..=layer {
                    let gz = (dz + 4) as usize;
                    if !grid[base + gx * 9 + gz] {
                        return (layer - 1) as i16;
                    }
                }
            }
        }
        4
    }

    pub async fn beacon_has_clear_sky(&self, pos: BlockPos) -> bool {
        use pumpkin_util::math::vector2::Vector2;
        use pumpkin_world::{
            block::registry::{get_block_by_state_id, get_state_by_state_id},
            chunk::{SUBCHUNKS_COUNT, SubchunkRef},
        };
        let Some(chunk) = self
            .level
            .try_get_chunk(Vector2::new(pos.0.x >> 4, pos.0.z >> 4))
            .map(|c| c.value().clone())
        else {
            return false;
        };
        let rx = (pos.0.x & 15) as usize;
        let rz = (pos.0.z & 15) as usize;
        let col = rz * 16 + rx;
        let start_y = (pos.0.y + 1).max(-64);
        if start_y >= 320 {
            return true;
        }
        let start_sec = ((start_y + 64) >> 4) as usize;
        let guard = chunk.read().await;
        for sec in start_sec..SUBCHUNKS_COUNT {
            let sec_base_y = (sec as i32) * 16 - 64;
            let ly_start = (start_y - sec_base_y).max(0) as usize;
            match guard.blocks.subchunk(sec) {
                SubchunkRef::Homogeneous(0) => continue,
                SubchunkRef::Homogeneous(sid) => {
                    if let (Some(block), Some(state)) =
                        (get_block_by_state_id(sid), get_state_by_state_id(sid))
                        && !state.air
                        && block.name != "bedrock"
                        && block.name != "beacon"
                        && !(block.name.contains("glass") && block.name != "tinted_glass")
                        && state.is_solid
                    {
                        return false;
                    }
                }
                SubchunkRef::Heterogeneous(blocks) => {
                    for ly in ly_start..16 {
                        let sid = blocks[ly * 256 + col];
                        if sid == 0 {
                            continue;
                        }
                        if let (Some(block), Some(state)) =
                            (get_block_by_state_id(sid), get_state_by_state_id(sid))
                            && !state.air
                            && block.name != "bedrock"
                            && block.name != "beacon"
                            && !(block.name.contains("glass") && block.name != "tinted_glass")
                            && state.is_solid
                        {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }

    /// Pulses all active beacons in the world (called every 80 ticks = 4 seconds, matching vanilla).
    pub async fn tick_beacons(&self, players: &[Arc<Player>]) {
        if players.is_empty() {
            return;
        }
        let snapshot: Vec<(BlockPos, ActiveBeacon)> = {
            let store = self.beacons.read().unwrap_or_else(|e| e.into_inner());
            if store.entries.is_empty() {
                return;
            }
            store.entries.iter().map(|(&p, &c)| (p, c)).collect()
        };

        let mut stale = Vec::new();
        for (pos, cfg) in snapshot {
            let Some(sid) = crate::entity::ai::path::loaded_state(self, pos).await else {
                // Chunk not loaded; keep persisted entry until loaded.
                continue;
            };
            if pumpkin_world::block::registry::get_block_id_by_state_id(sid)
                != Some(pumpkin_data::block::Block::BEACON.id)
            {
                stale.push(pos);
                continue;
            }
            let level = self.beacon_pyramid_level(pos).await;
            if level <= 0 || !self.beacon_has_clear_sky(pos).await {
                continue;
            }
            let Some((primary_kind, min_level)) = primary_effect(cfg.primary) else {
                continue;
            };
            if level < min_level {
                continue;
            }
            let radius = f64::from(level) * 10.0 + 10.0;
            let duration = 180 + i32::from(level) * 40;
            let amplifier = u8::from(level == 4 && cfg.secondary == Some(cfg.primary));
            let give_regen = level == 4 && cfg.secondary == Some(Effect::Regeneration as i32);

            let bx = f64::from(pos.0.x) + 0.5;
            let by = f64::from(pos.0.y);
            let bz = f64::from(pos.0.z) + 0.5;

            for player in players {
                let p = player.position();
                if (p.x - bx).abs() <= radius && (p.z - bz).abs() <= radius && p.y >= by - radius {
                    player
                        .receive_effect(primary_kind, duration, amplifier, 1.0)
                        .await;
                    if give_regen {
                        player
                            .receive_effect(Effect::Regeneration, duration, 0, 1.0)
                            .await;
                    }
                }
            }
        }

        if !stale.is_empty() {
            let mut store = self.beacons.write().unwrap_or_else(|e| e.into_inner());
            for pos in stale {
                store.entries.remove(&pos);
            }
            let world_path = pumpkin_config::BASIC_CONFIG.get_world_path();
            if let Err(err) = store.save(&world_path) {
                log::error!("Failed to prune stale beacons: {err}");
            }
        }
    }
}
