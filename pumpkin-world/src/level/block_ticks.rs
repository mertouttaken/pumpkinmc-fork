use super::{BlockPos, ScheduledTick, TickPriority, Vector2};
use std::collections::{BTreeMap, HashMap};

// Sequence breaks ties in insertion order, independently of target or delay.
type Target = (i32, i32, i32, u16);
type ChunkIndex = BTreeMap<(Target, u64), u64>;

fn target(pos: BlockPos, block: u16) -> Target {
    (pos.0.x, pos.0.y, pos.0.z, block)
}

fn chunk(pos: BlockPos) -> Vector2<i32> {
    pos.chunk_and_chunk_relative_position().0
}

/// Both indexes are updated under Level's existing tick lock. Deadlines are
/// relative to block tick advances, independent of wall time and /time changes.
#[derive(Default)]
pub(super) struct BlockTicks {
    now: u64,
    next: u64,
    due: BTreeMap<(u64, u64), ScheduledTick>,
    chunks: HashMap<Vector2<i32>, ChunkIndex>,
}

impl BlockTicks {
    pub(super) fn is_empty(&self) -> bool {
        self.due.is_empty()
    }

    pub(super) fn push(&mut self, tick: ScheduledTick) {
        // Zero and one both fire on the next advance. Preserve the submitted
        // zero in snapshots taken before then.
        let deadline = self.now + u64::from(tick.delay.max(1));
        let seq = self.next;
        self.next += 1;
        self.chunks
            .entry(chunk(tick.block_pos))
            .or_default()
            .insert(
                (target(tick.block_pos, tick.target_block_id), seq),
                deadline,
            );
        self.due.insert((deadline, seq), tick);
    }

    pub(super) fn contains(&self, pos: BlockPos, block: u16) -> bool {
        let key = target(pos, block);
        self.chunks
            .get(&chunk(pos))
            .is_some_and(|index| index.range((key, 0)..=(key, u64::MAX)).next().is_some())
    }

    pub(super) fn set_unique(
        &mut self,
        block: u16,
        pos: BlockPos,
        delay: Option<u16>,
        priority: TickPriority,
    ) {
        let coord = chunk(pos);
        let key = target(pos, block);
        if let Some(index) = self.chunks.get_mut(&coord) {
            let mut matches = index.range((key, 0)..=(key, u64::MAX));
            // Keep the oldest insertion, even when a later duplicate is due sooner.
            let keep = delay.is_some() && matches.next().is_some();
            let first = matches.next().map(|(&(_, seq), &due)| (due, seq));
            if let Some((first_due, first_seq)) = first {
                let second = matches.next().map(|(&(_, seq), &due)| (due, seq));
                if let Some((second_due, second_seq)) = second {
                    let mut remove = vec![(first_due, first_seq), (second_due, second_seq)];
                    remove.extend(matches.map(|(&(_, seq), &due)| (due, seq)));
                    for (due, seq) in remove {
                        index.remove(&(key, seq));
                        self.due.remove(&(due, seq));
                    }
                } else {
                    drop(matches);
                    index.remove(&(key, first_seq));
                    self.due.remove(&(first_due, first_seq));
                }
                if index.is_empty() {
                    self.chunks.remove(&coord);
                }
            }
            if keep {
                return;
            }
        }
        if let Some(delay) = delay {
            self.push(ScheduledTick {
                block_pos: pos,
                delay,
                priority,
                target_block_id: block,
            });
        }
    }

    pub(super) fn advance(&mut self) -> Vec<ScheduledTick> {
        self.now += 1;
        let mut ready = Vec::new();
        let mut sorted = true;
        let mut prev_priority: Option<TickPriority> = None;
        while self
            .due
            .first_key_value()
            .is_some_and(|(&(due, _), _)| due <= self.now)
        {
            let ((_, mut seq), mut tick) = self.due.pop_first().unwrap();
            let coord = chunk(tick.block_pos);
            let std::collections::hash_map::Entry::Occupied(mut entry) = self.chunks.entry(coord)
            else {
                unreachable!("due tick missing from chunk index");
            };
            let index = entry.get_mut();
            loop {
                index.remove(&(target(tick.block_pos, tick.target_block_id), seq));
                if let Some(prev) = prev_priority
                    && tick.priority < prev
                {
                    sorted = false;
                }
                prev_priority = Some(tick.priority);
                tick.delay = 0;
                ready.push(tick);
                let next_same_chunk =
                    self.due
                        .first_key_value()
                        .is_some_and(|(&(next_due, _), next_tick)| {
                            next_due <= self.now && chunk(next_tick.block_pos) == coord
                        });
                if !next_same_chunk {
                    break;
                }
                let ((_, next_seq), next_tick) = self.due.pop_first().unwrap();
                seq = next_seq;
                tick = next_tick;
            }
            if index.is_empty() {
                entry.remove();
            }
        }
        if !sorted {
            ready.sort_by_key(|tick| tick.priority);
        }
        ready
    }

    pub(super) fn snapshot(&self, coord: &Vector2<i32>) -> Vec<ScheduledTick> {
        let Some(index) = self.chunks.get(coord) else {
            return Vec::new();
        };
        let mut ordered: Vec<_> = index.iter().map(|(&(_, seq), &due)| (seq, due)).collect();
        ordered.sort_unstable_by_key(|&(seq, _)| seq);
        ordered
            .into_iter()
            .map(|(seq, due)| {
                let mut tick = self.due[&(due, seq)].clone();
                tick.delay = tick.delay.min((due - self.now) as u16);
                tick
            })
            .collect()
    }

    pub(super) fn evict(&mut self, coord: &Vector2<i32>) {
        if let Some(index) = self.chunks.remove(coord) {
            for ((_, seq), due) in index {
                self.due.remove(&(due, seq));
            }
        }
    }
}
