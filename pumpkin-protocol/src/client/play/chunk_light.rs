//! Protocol 769 lighting for the center chunk and the cells that can reach it.
//! A path loses at least one level per step after leaving direct sunlight.
use crate::codec::bit_set::BitSet;
use pumpkin_world::{
    block::registry::{
        LIGHT_FACE_NEG_X, LIGHT_FACE_NEG_Y, LIGHT_FACE_NEG_Z, LIGHT_FACE_POS_X, LIGHT_FACE_POS_Y,
        LIGHT_FACE_POS_Z, get_face_occlusion_by_state_id, get_light_props_by_state_id,
    },
    chunk::{ChunkData, SUBCHUNKS_COUNT, SubchunkRef},
};

const HEIGHT: usize = SUBCHUNKS_COUNT * 16;
const SIDE: usize = 48;
const STRIDE: usize = HEIGHT + 2;
const COLS: usize = SIDE * SIDE;
type Buckets = [Vec<u32>; 16];

#[derive(Clone, Copy, Default)]
pub struct ChunkLightNeighbors<'a> {
    pub west: Option<&'a ChunkData>,
    pub east: Option<&'a ChunkData>,
    pub north: Option<&'a ChunkData>,
    pub south: Option<&'a ChunkData>,
    pub northwest: Option<&'a ChunkData>,
    pub northeast: Option<&'a ChunkData>,
    pub southwest: Option<&'a ChunkData>,
    pub southeast: Option<&'a ChunkData>,
}

// One packed byte per cell: opacity above, current light level below. The
// block-light plane is reused for sky after the block sections are encoded.
struct Grid {
    cells: Vec<u8>,
    faces: Vec<u8>,
    distance: [u8; COLS],
    roof: [u16; COLS],
    buckets: Buckets,
    center_roof: usize,
    has_light: bool,
}

impl Grid {
    fn new() -> Self {
        Self {
            cells: vec![0; COLS * STRIDE],
            faces: vec![0; COLS * STRIDE],
            distance: [15; COLS],
            roof: [0; COLS],
            buckets: Default::default(),
            center_roof: 0,
            has_light: false,
        }
    }

    fn load(&mut self, chunk: &ChunkData, x0: usize, z0: usize) {
        let gap = |v: usize| v.abs_diff(v.clamp(16, 31));
        let mut columns = [0; 256];
        for (i, col) in columns.iter_mut().enumerate() {
            let x = x0 + i % 16;
            let z = z0 + i / 16;
            let distance = gap(x) + gap(z);
            if distance < 15 {
                *col = z * SIDE + x;
                self.distance[*col] = distance as u8;
            }
        }
        for sec in 0..SUBCHUNKS_COUNT {
            let data = chunk.blocks.subchunk(sec);
            if matches!(data, SubchunkRef::Homogeneous(0)) {
                continue;
            }
            for (i, &col) in columns.iter().enumerate() {
                if col == 0 {
                    continue;
                }
                let distance = self.distance[col];
                for dy in 0..16 {
                    let state = match data {
                        SubchunkRef::Homogeneous(id) => id,
                        SubchunkRef::Heterogeneous(ids) => ids[dy * 256 + i],
                    };
                    if state == 0 {
                        continue;
                    }
                    let packed = get_light_props_by_state_id(state);
                    let face = get_face_occlusion_by_state_id(state);
                    if packed == 0 && face == 0 {
                        continue;
                    }
                    let y = sec * 16 + dy + 1;
                    let idx = col * STRIDE + y;
                    self.cells[idx] = packed;
                    self.faces[idx] = face;
                    if packed >> 4 != 0 || (face & (LIGHT_FACE_NEG_Y | LIGHT_FACE_POS_Y)) != 0 {
                        self.roof[col] = y as u16;
                        if distance == 0 {
                            self.center_roof = self.center_roof.max(y);
                        }
                    }
                    let level = packed & 15;
                    if level > distance {
                        self.has_light = true;
                        if level > 1 {
                            self.buckets[level as usize].push(idx as u32);
                        }
                    }
                }
            }
        }
    }

    fn spread(&mut self) {
        for level in (2..=15u8).rev() {
            while let Some(idx) = self.buckets[level as usize].pop() {
                let i = idx as usize;
                if self.cells[i] & 15 != level {
                    continue;
                }
                let out_faces = self.faces[i];
                // The 14-cell reach leaves a guard ring on all four sides.
                for (next, exit_bit, entry_bit) in [
                    (i - STRIDE, LIGHT_FACE_NEG_X, LIGHT_FACE_POS_X),
                    (i + STRIDE, LIGHT_FACE_POS_X, LIGHT_FACE_NEG_X),
                    (i - SIDE * STRIDE, LIGHT_FACE_NEG_Z, LIGHT_FACE_POS_Z),
                    (i + SIDE * STRIDE, LIGHT_FACE_POS_Z, LIGHT_FACE_NEG_Z),
                    (i - 1, LIGHT_FACE_NEG_Y, LIGHT_FACE_POS_Y),
                    (i + 1, LIGHT_FACE_POS_Y, LIGHT_FACE_NEG_Y),
                ] {
                    if (out_faces & exit_bit != 0) || (self.faces[next] & entry_bit != 0) {
                        continue;
                    }
                    let old = self.cells[next];
                    let value = level.saturating_sub((old >> 4).max(1));
                    if value <= old & 15 || value <= self.distance[next / STRIDE] {
                        continue;
                    }
                    self.cells[next] = (old & 0xf0) | value;
                    if value > 1 {
                        self.buckets[value as usize].push(next as u32);
                    }
                }
            }
        }
    }

    fn sky(&mut self) {
        for col in 0..COLS {
            let distance = self.distance[col];
            if distance == 15 {
                continue;
            }
            let base = col * STRIDE;
            let roof = self.roof[col] as usize;
            let cells = &mut self.cells[base..base + STRIDE];
            let faces = &self.faces[base..base + STRIDE];
            cells[roof + 1..=HEIGHT].fill(15);
            // Vertical full sunlight is free until attenuated or blocked by an occluding horizontal face.
            let mut level = 15u8;
            for y in (1..=roof).rev() {
                let opacity = cells[y] >> 4;
                let face = faces[y];
                if face & LIGHT_FACE_POS_Y != 0 {
                    level = 0;
                } else if opacity > 0 || level < 15 {
                    level = level.saturating_sub(opacity.max(1));
                }
                cells[y] = (opacity << 4) | level;
                if level > 1 && level > distance {
                    self.buckets[level as usize].push((base + y) as u32);
                }
                if face & LIGHT_FACE_NEG_Y != 0 {
                    level = 0;
                }
            }
            // Only exposed faces beside a higher roof can spread full sun.
            let high = [col - 1, col + 1, col - SIDE, col + SIDE]
                .into_iter()
                .map(|c| self.roof[c] as usize)
                .max()
                .unwrap();
            for y in roof + 1..=high {
                self.buckets[15].push((base + y) as u32);
            }
        }
        self.spread();
    }

    fn sections(&self, height: usize, sky: bool) -> (BitSet, BitSet, Vec<[u8; 2048]>) {
        let mut mask = 0i64;
        let mut sections = Vec::new();
        for sec in 0..SUBCHUNKS_COUNT {
            let mut bytes = [0u8; 2048];
            if sec * 16 >= height {
                if !sky {
                    continue;
                }
                bytes.fill(255);
            } else {
                let mut any = false;
                for z in 0..16 {
                    for x in (0..16).step_by(2) {
                        let base = ((16 + z) * SIDE + 16 + x) * STRIDE + sec * 16 + 1;
                        for y in 0..16 {
                            let byte =
                                (self.cells[base + y] & 15) | (self.cells[base + STRIDE + y] << 4);
                            bytes[y * 128 + z * 8 + x / 2] = byte;
                            any |= byte != 0;
                        }
                    }
                }
                if !any {
                    continue;
                }
            }
            mask |= 1 << (sec + 1);
            sections.push(bytes);
        }
        if sky {
            mask |= 1 << (SUBCHUNKS_COUNT + 1);
            sections.push([255; 2048]);
        }
        let all = (1i64 << (SUBCHUNKS_COUNT + 2)) - 1;
        (
            BitSet(Box::new([mask])),
            BitSet(Box::new([all ^ mask])),
            sections,
        )
    }
}

pub fn build_chunk_light(
    chunk: &ChunkData,
) -> (
    BitSet,
    BitSet,
    BitSet,
    BitSet,
    Vec<[u8; 2048]>,
    Vec<[u8; 2048]>,
) {
    build_chunk_light_with_neighbors(chunk, ChunkLightNeighbors::default())
}

pub fn build_chunk_light_with_neighbors(
    chunk: &ChunkData,
    neighbors: ChunkLightNeighbors<'_>,
) -> (
    BitSet,
    BitSet,
    BitSet,
    BitSet,
    Vec<[u8; 2048]>,
    Vec<[u8; 2048]>,
) {
    let mut grid = Grid::new();
    for (chunk, x, z) in [
        (Some(chunk), 16, 16),
        (neighbors.west, 0, 16),
        (neighbors.east, 32, 16),
        (neighbors.north, 16, 0),
        (neighbors.south, 16, 32),
        (neighbors.northwest, 0, 0),
        (neighbors.northeast, 32, 0),
        (neighbors.southwest, 0, 32),
        (neighbors.southeast, 32, 32),
    ] {
        if let Some(c) = chunk {
            grid.load(c, x, z);
        }
    }
    // Keep vertical padding opaque. Missing horizontal columns have distance 15.
    if grid.has_light || grid.center_roof > 0 {
        for col in 0..COLS {
            if grid.distance[col] != 15 {
                grid.cells[col * STRIDE] = 0xf0;
                grid.cells[col * STRIDE + HEIGHT + 1] = 0xf0;
            }
        }
    }
    if grid.has_light {
        grid.spread();
    }
    let (block_mask, empty_block_mask, block_sections) =
        grid.sections(if grid.has_light { HEIGHT } else { 0 }, false);
    if grid.center_roof > 0 {
        grid.sky();
    }
    let (sky_mask, empty_sky_mask, sky_sections) = grid.sections(grid.center_roof, true);
    (
        sky_mask,
        block_mask,
        empty_sky_mask,
        empty_block_mask,
        sky_sections,
        block_sections,
    )
}
