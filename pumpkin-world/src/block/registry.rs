use pumpkin_data::block::Block;
use pumpkin_data::block::BlockState;
use pumpkin_data::block::BlockStateRef;
use pumpkin_data::block::COLLISION_SHAPES;
use pumpkin_data::block::CollisionShape;
use std::sync::LazyLock;

static STATE_LUMINANCE: LazyLock<Box<[u8]>> = LazyLock::new(|| {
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
            table[idx] = state.get_state().luminance.min(15);
        }
    }
    table.into_boxed_slice()
});

#[inline]
pub fn get_luminance_by_state_id(id: u16) -> u8 {
    STATE_LUMINANCE.get(id as usize).copied().unwrap_or(0)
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
