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
}

impl BeaconStore {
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
        Ok(Self { entries })
    }

    pub fn save(&self, world_path: &Path) -> io::Result<()> {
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
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, data)?;
        fs::rename(&tmp, &path)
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
        if !self.get_block(&pos).await.is_ok_and(|b| b.name == "beacon") {
            return 0;
        }
        for layer in 1..=4 {
            for x in -layer..=layer {
                for z in -layer..=layer {
                    let below = BlockPos::new(pos.0.x + x, pos.0.y - layer, pos.0.z + z);
                    if !self.get_block(&below).await.is_ok_and(|b| {
                        matches!(
                            b.name,
                            "iron_block"
                                | "gold_block"
                                | "emerald_block"
                                | "diamond_block"
                                | "netherite_block"
                        )
                    }) {
                        return (layer - 1) as i16;
                    }
                }
            }
        }
        4
    }

    pub async fn beacon_has_clear_sky(&self, pos: BlockPos) -> bool {
        for y in (pos.0.y + 1)..320 {
            let check = BlockPos::new(pos.0.x, y, pos.0.z);
            let Ok((block, state)) = self.get_block_and_block_state(&check).await else {
                return false;
            };
            if state.air {
                continue;
            }
            // Glass (except tinted glass), bedrock, and beacons let the beam pass through.
            if block.name == "bedrock"
                || block.name == "beacon"
                || (block.name.contains("glass") && block.name != "tinted_glass")
            {
                continue;
            }
            if state.is_solid {
                return false;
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
            let Ok(block) = self.get_block(&pos).await else {
                // Chunk not loaded; keep persisted entry until loaded.
                continue;
            };
            if block.name != "beacon" {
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
