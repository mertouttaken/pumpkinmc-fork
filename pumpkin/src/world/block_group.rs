//! Checked writes for piston movement and growth of ordinary blocks.
use super::{Block, BlockChange, BlockFlags, ChunkRelativeBlockCoordinates, World, bubbles};
use pumpkin_util::math::position::BlockPos;
use std::{collections::HashMap, sync::Arc};

impl World {
    /// A plan must observe every written cell. Extra observations guard dependencies
    /// such as a crop support or an adjacent slime attachment. No block entities
    /// or paired plants may be displaced by this path.
    pub(crate) async fn commit_block_group(
        self: &Arc<Self>,
        observed: &HashMap<BlockPos, u16>,
        writes: &[(BlockPos, u16)],
        flags: BlockFlags,
    ) -> bool {
        let mut coords = Vec::new();
        for pos in observed.keys() {
            if !(-64..320).contains(&pos.0.y) {
                return false;
            }
            let coord = pos.chunk_and_chunk_relative_position().0;
            if !coords.contains(&coord) {
                coords.push(coord);
            }
        }
        // Lighting readers acquire neighboring chunks in this same order.
        coords.sort_unstable_by_key(|c| (c.x, c.z));
        let mut chunks = HashMap::with_capacity(coords.len());
        for coord in coords {
            let Some(chunk) = self.level.try_get_chunk(coord).map(|v| v.value().clone()) else {
                return false;
            };
            let guard = chunk.clone().write_owned().await;
            // Unload may have won while we were waiting for the write lock.
            if !self
                .level
                .try_get_chunk(coord)
                .is_some_and(|v| Arc::ptr_eq(v.value(), &chunk))
            {
                return false;
            }
            chunks.insert(coord, guard);
        }
        for (pos, &old) in observed {
            let (coord, rel) = pos.chunk_and_chunk_relative_position();
            if chunks[&coord]
                .blocks
                .get_block(ChunkRelativeBlockCoordinates::from(rel))
                != Some(old)
            {
                return false;
            }
        }
        let mut plan = Vec::with_capacity(writes.len());
        let mut targets = std::collections::HashSet::with_capacity(writes.len());
        for &(pos, next) in writes {
            let Some(&old) = observed.get(&pos) else {
                return false;
            };
            if !targets.insert(pos) {
                return false;
            }
            if old == next {
                continue;
            }
            let (Some((before, a)), Some((after, b))) = (
                super::get_block_and_state_by_state_id(old),
                super::get_block_and_state_by_state_id(next),
            ) else {
                return false;
            };
            if a.block_entity_type.is_some()
                || (b.block_entity_type.is_some() && !after.name.ends_with("_bed"))
                || matches!(before.name, "tall_grass" | "large_fern")
                || next == Block::WATER.default_state_id
            {
                return false;
            }
            plan.push((pos, old, next, before, after));
        }

        // No fallible checks or suspension points between the first and last write.
        let mut updates = self.unsent_block_changes.lock().await;
        let mut committed = Vec::with_capacity(plan.len());
        for (pos, old, next, before, after) in plan {
            let (coord, rel) = pos.chunk_and_chunk_relative_position();
            let chunk = chunks.get_mut(&coord).expect("validated chunk");
            let rel = ChunkRelativeBlockCoordinates::from(rel);
            chunk.dirty = true;
            self.invalidate_chunk_cache(coord);
            let released = self.devices.replace(pos, &before, &after, None);
            chunk.blocks.set_block(rel, next);
            updates.insert(pos, next);
            committed.push(BlockChange {
                position: pos,
                old,
                new: next,
                released,
                paired: None,
            });
        }
        // Propagate from the final arrangement, never through a temporary gap.
        for change in &committed {
            let (coord, rel) = change.position.chunk_and_chunk_relative_position();
            let chunk = chunks.get_mut(&coord).expect("validated chunk");
            let mut above = change.position;
            bubbles::propagate(
                &mut chunk.blocks,
                ChunkRelativeBlockCoordinates::from(rel),
                change.old,
                change.new,
                |state| {
                    above = above.up();
                    updates.insert(above, state);
                },
            );
        }
        drop(updates);
        drop(chunks);
        for change in committed {
            self.finish_block_change(change, flags).await;
        }
        true
    }
}
