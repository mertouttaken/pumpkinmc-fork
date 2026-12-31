use pumpkin_data::block::Block;
use pumpkin_data::block::BlockState;
use pumpkin_data::block::BlockStateRef;
use pumpkin_data::block::COLLISION_SHAPES;
use pumpkin_data::block::CollisionShape;
use std::sync::LazyLock;

/// Packed per-state light properties: high 4 bits = opacity (`0..=15`), low 4 bits = luminance (`0..=15`).
static STATE_LIGHT_PROPS: LazyLock<Box<[u8]>> = LazyLock::new(|| {
    let mut table = Vec::new();
    for block_id in 0..=u16::MAX {
        let Some(block) = Block::from_id(block_id) else {
            continue;
        };
        let is_tinted_glass = block.name == "tinted_glass";
        let attenuates_one = matches!(
            block.name,
            "water"
                | "lava"
                | "bubble_column"
                | "ice"
                | "frosted_ice"
                | "cobweb"
                | "powder_snow"
                | "slime_block"
                | "honey_block"
                | "spawner"
                | "beacon"
                | "conduit"
                | "chorus_plant"
                | "chorus_flower"
                | "end_gateway"
        ) || block.name.ends_with("_leaves");
        for state in block.states {
            let idx = state.id as usize;
            if idx >= table.len() {
                table.resize(idx + 1, 0);
            }
            let st = state.get_state();
            let lum = st.luminance.min(15);
            let opacity = match st.opacity {
                Some(op) => op.min(15) as u8,
                None if is_tinted_glass => 15,
                None if attenuates_one => 1,
                None => 0,
            };
            table[idx] = (opacity << 4) | lum;
        }
    }
    table.into_boxed_slice()
});

pub const LIGHT_FACE_NEG_X: u8 = 1 << 0;
pub const LIGHT_FACE_POS_X: u8 = 1 << 1;
pub const LIGHT_FACE_NEG_Z: u8 = 1 << 2;
pub const LIGHT_FACE_POS_Z: u8 = 1 << 3;
pub const LIGHT_FACE_NEG_Y: u8 = 1 << 4;
pub const LIGHT_FACE_POS_Y: u8 = 1 << 5;

/// Collision support includes opaque cubes and transparent blocks, independently of light.
pub fn support_faces(id: u16) -> u8 {
    get_state_by_state_id(id).map_or(0, |s| shape_face_mask(s.collision_shapes))
}
fn shape_face_mask(shapes: &[u16]) -> u8 {
    if shapes.is_empty() {
        return 0;
    }
    let row_bits = |a: usize, b: usize| -> u16 {
        let a = a.min(16);
        let b = b.min(16);
        if a >= b {
            0
        } else if b - a >= 16 {
            u16::MAX
        } else {
            (((1u32 << (b - a)) - 1) << a) as u16
        }
    };
    let to_grid = |v: f64| (v * 16.0).round().clamp(0.0, 16.0) as usize;
    let mut neg_x = [0u16; 16];
    let mut pos_x = [0u16; 16];
    let mut neg_z = [0u16; 16];
    let mut pos_z = [0u16; 16];
    let mut neg_y = [0u16; 16];
    let mut pos_y = [0u16; 16];
    for &shape_id in shapes {
        let Some(s) = COLLISION_SHAPES.get(shape_id as usize) else {
            continue;
        };
        let (x0, y0, z0) = (to_grid(s.min[0]), to_grid(s.min[1]), to_grid(s.min[2]));
        let (x1, y1, z1) = (to_grid(s.max[0]), to_grid(s.max[1]), to_grid(s.max[2]));
        if x0 == 0 {
            let bits = row_bits(z0, z1);
            for row in &mut neg_x[y0..y1] {
                *row |= bits;
            }
        }
        if x1 == 16 {
            let bits = row_bits(z0, z1);
            for row in &mut pos_x[y0..y1] {
                *row |= bits;
            }
        }
        if z0 == 0 {
            let bits = row_bits(x0, x1);
            for row in &mut neg_z[y0..y1] {
                *row |= bits;
            }
        }
        if z1 == 16 {
            let bits = row_bits(x0, x1);
            for row in &mut pos_z[y0..y1] {
                *row |= bits;
            }
        }
        if y0 == 0 {
            let bits = row_bits(x0, x1);
            for row in &mut neg_y[z0..z1] {
                *row |= bits;
            }
        }
        if y1 == 16 {
            let bits = row_bits(x0, x1);
            for row in &mut pos_y[z0..z1] {
                *row |= bits;
            }
        }
    }
    let full = [u16::MAX; 16];
    let mut mask = 0u8;
    for (grid, bit) in [
        (&neg_x, LIGHT_FACE_NEG_X),
        (&pos_x, LIGHT_FACE_POS_X),
        (&neg_z, LIGHT_FACE_NEG_Z),
        (&pos_z, LIGHT_FACE_POS_Z),
        (&neg_y, LIGHT_FACE_NEG_Y),
        (&pos_y, LIGHT_FACE_POS_Y),
    ] {
        if *grid == full {
            mask |= bit;
        }
    }
    mask
}

/// Packed per-state directional face occlusion mask (`LIGHT_FACE_*`) for partial-shape solid occluders
/// (`slabs`, `stairs`, `farmland`, `dirt_path`, `snow`, `daylight_detector`, `stonecutter`, `enchanting_table`, etc.).
static STATE_FACE_OCCLUSION: LazyLock<Box<[u8]>> = LazyLock::new(|| {
    let mut table = Vec::new();
    for block_id in 0..=u16::MAX {
        let Some(block) = Block::from_id(block_id) else {
            continue;
        };
        for state in block.states {
            let idx = state.id as usize;
            if idx >= table.len() {
                table.resize(idx + 1, 0);
            }
            let st = state.get_state();
            let mask = match st.opacity {
                Some(op) if op < 15 && block.name == "snow" => LIGHT_FACE_NEG_Y,
                Some(op) if op < 15 && st.is_solid => shape_face_mask(st.collision_shapes),
                _ => 0,
            };
            table[idx] = mask;
        }
    }
    table.into_boxed_slice()
});

#[inline]
pub fn get_face_occlusion_by_state_id(id: u16) -> u8 {
    STATE_FACE_OCCLUSION.get(id as usize).copied().unwrap_or(0)
}

/// Returns packed `(opacity << 4) | luminance` for a block state ID in O(1).
#[inline]
pub fn get_light_props_by_state_id(id: u16) -> u8 {
    STATE_LIGHT_PROPS.get(id as usize).copied().unwrap_or(0)
}

#[inline]
pub fn get_luminance_by_state_id(id: u16) -> u8 {
    get_light_props_by_state_id(id) & 0x0F
}

#[inline]
pub fn get_opacity_by_state_id(id: u16) -> u8 {
    get_light_props_by_state_id(id) >> 4
}

pub fn get_block(registry_id: &str) -> Option<Block> {
    let key = registry_id.replace("minecraft:", "");
    Block::from_registry_key(key.as_str())
}

pub fn get_block_by_id(id: u16) -> Option<Block> {
    Block::from_id(id)
}

// Built once from the generated registry. Gaps remain invalid, even for sparse IDs.
static STATE_REFS: LazyLock<Box<[Option<&'static BlockStateRef>]>> = LazyLock::new(|| {
    let mut refs = Vec::new();
    for block in (0..=u16::MAX).filter_map(Block::from_id) {
        for state in block.states {
            let index = usize::from(state.id);
            if index >= refs.len() {
                refs.resize(index + 1, None);
            }
            refs[index] = Some(state);
        }
    }
    refs.into_boxed_slice()
});

// Direct O(1) state_id -> block_id table (`u16::MAX` marks unassigned gaps).
static STATE_BLOCK_IDS: LazyLock<Box<[u16]>> = LazyLock::new(|| {
    let mut ids = Vec::new();
    for block in (0..=u16::MAX).filter_map(Block::from_id) {
        for state in block.states {
            let index = usize::from(state.id);
            if index >= ids.len() {
                ids.resize(index + 1, u16::MAX);
            }
            ids[index] = block.id;
        }
    }
    ids.into_boxed_slice()
});

#[inline]
pub fn get_block_id_by_state_id(id: u16) -> Option<u16> {
    STATE_BLOCK_IDS
        .get(usize::from(id))
        .copied()
        .filter(|&block_id| block_id != u16::MAX)
}

#[inline]
fn state_ref(id: u16) -> Option<&'static BlockStateRef> {
    STATE_REFS.get(usize::from(id)).copied().flatten()
}

#[inline]
pub fn get_state_by_state_id(id: u16) -> Option<BlockState> {
    Some(state_ref(id)?.get_state())
}

pub fn get_block_by_state_id(id: u16) -> Option<Block> {
    Block::from_state_id(id)
}

pub fn get_block_and_state_by_state_id(id: u16) -> Option<(Block, BlockState)> {
    Some((Block::from_state_id(id)?, get_state_by_state_id(id)?))
}

pub fn get_block_by_item(item_id: u16) -> Option<Block> {
    Block::from_item_id(item_id)
}

/// Borrow the generated shape IDs without allocating or copying bounding boxes.
#[derive(Clone, Copy, Default)]
pub struct CollisionShapes(&'static [u16]);

impl CollisionShapes {
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[inline]
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &'static CollisionShape> {
        self.0.iter().map(|&id| &COLLISION_SHAPES[usize::from(id)])
    }
}

#[inline]
pub fn collision_shapes(state_id: u16) -> Option<CollisionShapes> {
    let index = state_ref(state_id)?.state_idx;
    Some(CollisionShapes(
        pumpkin_data::block::BLOCK_STATES[usize::from(index)].collision_shapes,
    ))
}

pub fn get_block_collision_shapes(state_id: u16) -> Option<Vec<CollisionShape>> {
    Some(collision_shapes(state_id)?.iter().copied().collect())
}
