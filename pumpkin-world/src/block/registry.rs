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

pub fn get_state_by_state_id(id: u16) -> Option<BlockState> {
    if let Some(block) = Block::from_state_id(id) {
        let state: &BlockStateRef = block.states.iter().find(|state| state.id == id)?;
        Some(state.get_state())
    } else {
        None
    }
}

pub fn get_block_by_state_id(id: u16) -> Option<Block> {
    Block::from_state_id(id)
}

pub fn get_block_and_state_by_state_id(id: u16) -> Option<(Block, BlockState)> {
    if let Some(block) = Block::from_state_id(id) {
        let state: &BlockStateRef = block.states.iter().find(|state| state.id == id)?;
        Some((block, state.get_state()))
    } else {
        None
    }
}

pub fn get_block_by_item(item_id: u16) -> Option<Block> {
    Block::from_item_id(item_id)
}

pub fn get_block_collision_shapes(state_id: u16) -> Option<Vec<CollisionShape>> {
    let state = get_state_by_state_id(state_id)?;
    let mut shapes: Vec<CollisionShape> = vec![];
    for i in 0..state.collision_shapes.len() {
        let shape = &COLLISION_SHAPES[state.collision_shapes[i] as usize];
        shapes.push(*shape);
    }
    Some(shapes)
}
