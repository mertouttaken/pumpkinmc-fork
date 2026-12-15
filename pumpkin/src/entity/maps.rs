use super::player::Player;
use crate::world::World;
use pumpkin_data::item::Item;
use pumpkin_protocol::{
    client::play::{CMapPixels, MapDecoration, MapPatch},
    codec::var_int::VarInt,
    ser::{NetworkReadExt, NetworkWriteExt},
};
use pumpkin_util::{
    GameMode,
    math::{position::BlockPos, vector2::Vector2},
};
use pumpkin_world::{
    block::registry::get_block_by_state_id, coordinates::ChunkRelativeBlockCoordinates,
    item::ItemStack,
};
use serde::{Deserialize, Serialize};
use std::{fs, io, sync::atomic::Ordering::Relaxed};

#[derive(Serialize, Deserialize, Clone)]
pub struct Chart {
    x: i32,
    z: i32,
    scale: u8,
    locked: bool,
    pixels: Vec<u8>,
}
fn center(n: i32, scale: u8) -> i32 {
    let size = 128 << scale;
    (n + 64).div_euclid(size) * size + size / 2 - 64
}
impl Chart {
    fn new(x: i32, z: i32, scale: u8) -> Self {
        Self {
            x: center(x, scale),
            z: center(z, scale),
            scale,
            locked: false,
            pixels: vec![0; 16384],
        }
    }
}
fn key(s: &ItemStack) -> Option<usize> {
    if s.item.id != Item::FILLED_MAP.id {
        return None;
    }
    let raw = &s.patch.added.iter().find(|v| v.0 == 36)?.1;
    usize::try_from(raw.as_slice().get_var_int().ok()?.0).ok()
}
fn register(all: &mut Vec<Chart>, chart: Chart, item: &mut ItemStack) {
    let mut bytes = vec![];
    bytes
        .write_var_int(&VarInt(all.len() as i32))
        .expect("map id");
    item.patch.added.retain(|v| !matches!(v.0, 36 | 38));
    item.patch.removed.retain(|v| v != &36);
    item.patch.added.push((36, bytes));
    all.push(chart);
}
const FILE: &str = "pumpkin-maps-v1.json";
pub fn load() -> io::Result<Vec<Chart>> {
    let path = pumpkin_config::BASIC_CONFIG.get_world_path().join(FILE);
    let data = match fs::read(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        v => v?,
    };
    let all: Vec<Chart> = serde_json::from_slice(&data)?;
    if all.iter().any(|m| m.scale > 4 || m.pixels.len() != 16384) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(all)
}
impl World {
    pub async fn save_maps(&self) -> io::Result<()> {
        let maps = self.maps.lock().await;
        if maps.is_empty() {
            return Ok(());
        }
        let path = pumpkin_config::BASIC_CONFIG.get_world_path().join(FILE);
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec(&*maps)?)?;
        fs::rename(tmp, path)
    }
    pub async fn finish_map(&self, out: &mut ItemStack, action: &str) -> bool {
        let Some(id) = key(out) else {
            return false;
        };
        let mut all = self.maps.lock().await;
        let Some(old) = all.get(id) else {
            return false;
        };
        let chart = match action {
            "paper" if old.scale < 4 && !old.locked => Chart::new(old.x, old.z, old.scale + 1),
            "glass_pane" if !old.locked => Chart {
                locked: true,
                ..old.clone()
            },
            "map" => return true,
            _ => return false,
        };
        register(&mut all, chart, out);
        true
    }
    // Sample only resident chunks. Rendering a map must not request world generation.
    fn surface(&self, x: i32, z: i32) -> Option<u8> {
        let entry = self
            .level
            .loaded_chunks
            .get(&Vector2::new(x >> 4, z >> 4))?;
        let chunk = entry.try_read().ok()?;
        let (_, relative) = BlockPos::new(x, 0, z).chunk_and_chunk_relative_position();
        let mut at = ChunkRelativeBlockCoordinates::from(relative);
        for y in (-64..320).rev() {
            at.y = pumpkin_world::coordinates::Height(y);
            let id = chunk.blocks.get_block(at)?;
            if id == 0 {
                continue;
            }
            let b = get_block_by_state_id(id)?;
            let color = match b.name {
                "air" | "cave_air" | "void_air" | "glass" | "short_grass" | "tall_grass"
                | "fern" => continue,
                "grass_block" | "moss_block" => 1,
                "sand" | "sandstone" | "end_stone" => 2,
                "lava" | "fire" => 4,
                "ice" | "packed_ice" => 5,
                "snow" | "snow_block" => 8,
                "dirt" | "coarse_dirt" | "farmland" | "dirt_path" => 10,
                "water" | "kelp" | "seagrass" => 12,
                n if n.ends_with("_leaves") => 7,
                n if n.ends_with("_log") || n.ends_with("_planks") => 13,
                _ => 11,
            };
            return Some(color * 4 + if color == 12 { 1 } else { 2 });
        }
        Some(0)
    }
}
impl Player {
    pub async fn new_map(&self, slot: usize, s: &ItemStack) {
        let w = self.world().await;
        let p = self.position();
        let mut inv = self.inventory.lock().await;
        let Ok(cell) = inv.get_slot(slot) else {
            return;
        };
        let Some(current) = cell.as_mut() else {
            return;
        };
        if current != s {
            return;
        }
        let replace = current.item_count == 1 && self.gamemode.load() != GameMode::Creative;
        let mut out = ItemStack::new(1, Item::FILLED_MAP);
        register(
            &mut *w.maps.lock().await,
            Chart::new(p.x.floor() as i32, p.z.floor() as i32, 0),
            &mut out,
        );
        if replace {
            self.update_single_slot(&mut inv, slot, out).await;
        } else {
            if self.gamemode.load() != GameMode::Creative {
                current.item_count -= 1;
                let stack = current.clone();
                self.update_single_slot(&mut inv, slot, stack).await;
            }
            if let Some(empty) = inv.get_empty_slot_no_order() {
                self.update_single_slot(&mut inv, empty, out).await;
                return;
            }
            drop(inv);
            crate::block::drop_stack(&w, &self.living_entity.entity.block_pos.load(), out).await;
        }
    }
    pub async fn tick_map(&self) {
        let tick = self.tick_counter.load(Relaxed) as usize;
        if tick % 2 != 0 {
            return;
        }
        let mut ids = vec![];
        for hand in [0, 1] {
            if let Some((_, s)) = self.hand_stack(hand).await
                && let Some(id) = key(&s)
                && !ids.contains(&id)
            {
                ids.push(id);
            }
        }
        if ids.is_empty() {
            return;
        }
        let w = self.world().await;
        for id in ids {
            let mut all = w.maps.lock().await;
            let Some(chart) = all.get_mut(id) else {
                continue;
            };
            let stride = 1 << chart.scale;
            let p = self.position();
            let px = (p.x - chart.x as f64) / stride as f64;
            let pz = (p.z - chart.z as f64) / stride as f64;
            let row = (tick / 2 % 64) * 2;
            if !chart.locked {
                for i in row * 128..(row + 2) * 128 {
                    let x = (i % 128) as i32 - 64;
                    let z = (i / 128) as i32 - 64;
                    if (x as f64 - px).hypot(z as f64 - pz) > 128. / stride as f64 {
                        continue;
                    }
                    if let Some(color) = w.surface(chart.x + x * stride, chart.z + z * stride) {
                        chart.pixels[i] = color;
                    }
                }
            }
            if tick % 10 != 0 {
                continue;
            }
            let mut decorations = Vec::new();
            if px.abs() < 64. && pz.abs() < 64. {
                decorations.push(MapDecoration {
                    kind: VarInt(0),
                    x: (px * 2.) as i8,
                    z: (pz * 2.) as i8,
                    rotation: ((self.living_entity.entity.yaw.load() / 22.5).round() as i32)
                        .rem_euclid(16) as u8,
                    display_name: None,
                });
            }
            let packet = CMapPixels {
                id: id as i32,
                scale: chart.scale,
                locked: chart.locked,
                decorations: Some(decorations),
                patch: Some(MapPatch {
                    columns: 128,
                    rows: 128,
                    start_x: 0,
                    start_z: 0,
                    pixels: chart.pixels.clone(),
                }),
            };
            drop(all);
            self.client.enqueue_packet(&packet).await;
        }
    }
}
