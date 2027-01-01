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
    block::registry::get_block_by_state_id,
    chunk::{SUBCHUNKS_COUNT, SubchunkRef},
    item::ItemStack,
};
use serde::{Deserialize, Serialize};
use std::{fs, io, sync::atomic::Ordering::Relaxed};

fn default_dirty_rows() -> [u64; 128] {
    [0; 128]
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Chart {
    #[serde(default)]
    treasure: Option<(i32, i32)>,
    x: i32,
    z: i32,
    scale: u8,
    locked: bool,
    pixels: Vec<u8>,
    #[serde(skip)]
    revision: u64,
    #[serde(skip, default = "default_dirty_rows")]
    dirty_row_rev: [u64; 128],
}
fn center(n: i32, scale: u8) -> i32 {
    let size = 128 << scale;
    (n + 64).div_euclid(size) * size + size / 2 - 64
}
impl Chart {
    fn new(x: i32, z: i32, scale: u8) -> Self {
        Self {
            treasure: None,
            x: center(x, scale),
            z: center(z, scale),
            scale,
            locked: false,
            pixels: vec![0; 16384],
            revision: 0,
            dirty_row_rev: [0; 128],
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
pub fn load(root: &std::path::Path) -> io::Result<Vec<Chart>> {
    let path = root.join(FILE);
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
    pub(crate) async fn treasure_chart(&self, item: &mut ItemStack, x: i32, z: i32) {
        let mut chart = Chart::new(x, z, 1);
        chart.treasure = None;
        let mut all = self.maps.lock().await;
        let id = all.len();
        *item = ItemStack::new(1, Item::FILLED_MAP);
        register(&mut all, chart, item);
        drop(all);
        let level = self.level.clone();
        let pending = self.maps.clone();
        tokio::spawn(async move {
            static LIMIT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
            let Ok(_permit) = LIMIT.acquire().await else {
                return;
            };
            let Ok(found) = tokio::task::spawn_blocking(move || {
                level.locate("buried_treasure", Vector2::new(x, z))
            })
            .await
            else {
                return;
            };
            let mut maps = pending.lock().await;
            if let Some(chart) = maps.get_mut(id) {
                if let Some([tx, _, tz]) = found {
                    *chart = Chart::new(tx, tz, 1);
                    chart.treasure = Some((tx, tz));
                    chart.revision = 1;
                    chart.dirty_row_rev = [1; 128];
                } else {
                    chart.treasure = None;
                }
            }
        });
    }
    pub async fn save_maps(&self) -> io::Result<()> {
        let maps = self.maps.lock().await;
        if maps.is_empty() {
            return Ok(());
        }
        let path = self.level.root().join(FILE);
        let bytes = serde_json::to_vec(&*maps)?;
        pumpkin_world::data::write_bytes_atomic(&path, &bytes)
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
        let lx = (relative.x & 15) as usize;
        let lz = (relative.z & 15) as usize;
        let col = lz * 16 + lx;
        for sec in (0..SUBCHUNKS_COUNT).rev() {
            match chunk.blocks.subchunk(sec) {
                SubchunkRef::Homogeneous(0) => continue,
                SubchunkRef::Homogeneous(id) => {
                    if let Some(color) = map_block_color(id) {
                        return Some(color);
                    }
                }
                SubchunkRef::Heterogeneous(blocks) => {
                    for ly in (0..16).rev() {
                        let id = blocks[ly * 256 + col];
                        if id == 0 {
                            continue;
                        }
                        if let Some(color) = map_block_color(id) {
                            return Some(color);
                        }
                    }
                }
            }
        }
        Some(0)
    }
}

fn map_block_color(state_id: u16) -> Option<u8> {
    let b = get_block_by_state_id(state_id)?;
    let color = match b.name {
        "air" | "cave_air" | "void_air" | "glass" | "short_grass" | "tall_grass" | "fern" => {
            return None;
        }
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
    Some(color * 4 + if color == 12 { 1 } else { 2 })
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
        let mut ids = [None::<usize>; 2];
        let mut id_count = 0usize;
        {
            let inv = self.inventory.lock().await;
            for stack in [inv.held_item(), inv.offhand_slot()].into_iter().flatten() {
                if let Some(id) = key(stack)
                    && !ids[..id_count].contains(&Some(id))
                {
                    ids[id_count] = Some(id);
                    id_count += 1;
                }
            }
        }
        if id_count == 0 {
            return;
        }
        let w = self.world().await;
        for id in ids[..id_count].iter().flatten().copied() {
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
                    if let Some(color) = w.surface(chart.x + x * stride, chart.z + z * stride)
                        && chart.pixels[i] != color
                    {
                        chart.pixels[i] = color;
                        chart.revision = chart.revision.wrapping_add(1);
                        chart.dirty_row_rev[i / 128] = chart.revision;
                    }
                }
            }
            if tick % 10 != 0 {
                continue;
            }
            let mut decorations = Vec::new();
            if let Some((x, z)) = chart.treasure {
                decorations.push(MapDecoration {
                    kind: VarInt(26),
                    x: ((x - chart.x) * 2 / stride) as i8,
                    z: ((z - chart.z) * 2 / stride) as i8,
                    rotation: 0,
                    display_name: None,
                });
            }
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
            let last_rev = {
                let mut revs = self.map_revisions.lock().unwrap_or_else(|e| e.into_inner());
                let prev = revs.get(&id).copied();
                revs.insert(id, chart.revision);
                prev
            };
            let patch = match last_rev {
                None => Some(MapPatch {
                    columns: 128,
                    rows: 128,
                    start_x: 0,
                    start_z: 0,
                    pixels: chart.pixels.clone(),
                }),
                Some(rev) if rev == chart.revision => None,
                Some(rev) => {
                    let mut min_z = 128usize;
                    let mut max_z = 0usize;
                    for (z, &row_rev) in chart.dirty_row_rev.iter().enumerate() {
                        if row_rev != 0 && row_rev > rev {
                            min_z = min_z.min(z);
                            max_z = max_z.max(z);
                        }
                    }
                    if min_z <= max_z {
                        let rows = (max_z - min_z + 1) as u8;
                        Some(MapPatch {
                            columns: 128,
                            rows,
                            start_x: 0,
                            start_z: min_z as u8,
                            pixels: chart.pixels[min_z * 128..(max_z + 1) * 128].to_vec(),
                        })
                    } else {
                        None
                    }
                }
            };
            let packet = CMapPixels {
                id: id as i32,
                scale: chart.scale,
                locked: chart.locked,
                decorations: Some(decorations),
                patch,
            };
            drop(all);
            self.client.enqueue_packet(&packet).await;
        }
    }
}
