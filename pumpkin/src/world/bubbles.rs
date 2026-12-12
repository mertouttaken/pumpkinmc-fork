use pumpkin_data::block::{Block, BlockProperties, Boolean, BubbleColumnLikeProperties};
use pumpkin_world::{
    chunk::{ChunkBlocks, SUBCHUNKS_COUNT},
    coordinates::ChunkRelativeBlockCoordinates,
};

fn upward() -> u16 {
    BubbleColumnLikeProperties {
        drag: Boolean::False,
    }
    .to_state_id(&Block::BUBBLE_COLUMN)
}

fn supports(state: u16) -> bool {
    state == Block::SOUL_SAND.default_state_id || state == upward()
}

pub(super) fn resolve(
    blocks: &ChunkBlocks,
    mut pos: ChunkRelativeBlockCoordinates,
    state: u16,
) -> u16 {
    if state == Block::WATER.default_state_id && pos.y.get_absolute() > 0 {
        pos.y.0 -= 1;
        if blocks.get_block(pos).is_some_and(supports) {
            return upward();
        }
    }
    state
}

// A vertical column stays inside one chunk. Update it under the same write lock
// as its base and queue each state change for clients without recursive updates.
pub(super) fn propagate(
    blocks: &mut ChunkBlocks,
    mut pos: ChunkRelativeBlockCoordinates,
    old: u16,
    new: u16,
    mut changed: impl FnMut(u16),
) {
    let growing = supports(new);
    if growing == supports(old) {
        return;
    }
    let (from, to) = if growing {
        (Block::WATER.default_state_id, upward())
    } else {
        (upward(), Block::WATER.default_state_id)
    };
    for _ in usize::from(pos.y.get_absolute()) + 1..SUBCHUNKS_COUNT * 16 {
        pos.y.0 += 1;
        if blocks.get_block(pos) != Some(from) {
            break;
        }
        blocks.set_block(pos, to);
        changed(to);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumpkin_util::math::vector3::Vector3;

    #[test]
    fn grows_through_sources_only_and_reverts() {
        let at = |y| ChunkRelativeBlockCoordinates::from(Vector3::new(1, y, 1));
        let mut blocks = ChunkBlocks::Homogeneous(Block::AIR.default_state_id);
        let water = Block::WATER.default_state_id;
        let sand = Block::SOUL_SAND.default_state_id;
        blocks.set_block(at(60), sand);
        for y in 61..=63 {
            blocks.set_block(at(y), water)
        }
        blocks.set_block(at(64), water + 1);
        blocks.set_block(at(65), water);
        propagate(&mut blocks, at(60), 0, sand, |_| {});
        assert_eq!(blocks.get_block(at(63)), Some(upward()));
        assert_eq!(blocks.get_block(at(64)), Some(water + 1));
        assert_eq!(blocks.get_block(at(65)), Some(water));
        assert_eq!(resolve(&blocks, at(64), water), upward());
        blocks.set_block(at(60), 0);
        propagate(&mut blocks, at(60), sand, 0, |_| {});
        assert_eq!(blocks.get_block(at(63)), Some(water));
    }
}
