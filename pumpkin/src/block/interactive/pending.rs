//! Outputs rejected by entity limits belong to the world, even if the source breaks.
use super::{Stack, World};
use crate::block::blocks::redstone::dispenser::spawn_ejected_item;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::{block::BlockDirection, item::ItemStack};
use std::{
    collections::{HashMap, VecDeque},
    fs, io,
    path::Path,
    sync::{Arc, Mutex},
};

const FILE: &str = "pumpkin-pending-outputs-v1.json";
type Output = (BlockPos, i32, Stack);

#[derive(Default)]
struct Queue {
    items: VecDeque<Output>,
    counts: HashMap<BlockPos, usize>,
}

#[derive(Default)]
pub(crate) struct Pending {
    queue: Mutex<Queue>,
    draining: tokio::sync::Mutex<()>,
    failed: bool,
}

impl Pending {
    pub(super) fn load(path: &Path) -> Self {
        let read = || -> io::Result<Queue> {
            let bytes = match fs::read(path.join(FILE)) {
                Ok(data) => data,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Queue::default()),
                Err(e) => return Err(e),
            };
            // BlockPos serializes as a signed packed coordinate. Decode via i64
            // so positive JSON integers work even with a signed-only position visitor.
            let raw: VecDeque<(i64, i32, Stack)> = serde_json::from_slice(&bytes)?;
            let items: VecDeque<Output> = raw
                .into_iter()
                .map(|(packed, facing, stack)| (BlockPos::from_i64(packed), facing, stack))
                .collect();
            let mut counts = HashMap::new();
            for (pos, dir, stack) in &items {
                if BlockDirection::try_from(*dir).is_err() || stack.1 == 0 || stack.get().is_none()
                {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Invalid pending output",
                    ));
                }
                *counts.entry(*pos).or_default() += 1;
            }
            Ok(Queue { items, counts })
        };
        match read() {
            Ok(queue) => Self {
                queue: Mutex::new(queue),
                ..Self::default()
            },
            Err(e) => {
                log::error!("Cannot read {FILE}, pausing automatic outputs: {e}");
                Self {
                    failed: true,
                    ..Self::default()
                }
            }
        }
    }

    pub(super) fn save(&self, path: &Path) -> io::Result<()> {
        if self.failed {
            return Err(io::Error::other(
                "Refusing to overwrite unreadable pending outputs",
            ));
        }
        let data = serde_json::to_vec(&self.queue.lock().unwrap().items)?;
        pumpkin_world::data::write_bytes_atomic(&path.join(FILE), &data)
    }

    pub(crate) fn blocked(&self, pos: BlockPos) -> bool {
        self.failed || self.queue.lock().unwrap().counts.contains_key(&pos)
    }

    pub(crate) fn push(&self, pos: BlockPos, dir: BlockDirection, stack: &ItemStack) {
        let mut q = self.queue.lock().unwrap();
        q.items.push_back((pos, dir as i32, Stack::full(stack)));
        *q.counts.entry(pos).or_default() += 1;
    }

    pub(super) async fn retry(&self, world: &Arc<World>) {
        // One consumer. Keep the front in the save snapshot across awaits.
        let Ok(_drain) = self.draining.try_lock() else {
            return;
        };
        let budget = self.queue.lock().unwrap().items.len().min(16);
        for _ in 0..budget {
            let Some((pos, facing, stack)) = self.queue.lock().unwrap().items.front().cloned()
            else {
                break;
            };
            let (Ok(dir), Some(item)) = (BlockDirection::try_from(facing), stack.get()) else {
                break;
            };
            let loaded = |p: BlockPos| {
                world
                    .level
                    .try_get_chunk(p.chunk_and_chunk_relative_position().0)
                    .is_some()
            };
            let sent = loaded(pos)
                && loaded(pos.offset(dir.to_offset()))
                && spawn_ejected_item(world, pos, dir, item).await;
            let mut q = self.queue.lock().unwrap();
            if sent {
                q.items.pop_front();
                let n = q.counts.get_mut(&pos).unwrap();
                *n -= 1;
                if *n == 0 {
                    q.counts.remove(&pos);
                }
            } else {
                q.items.rotate_left(1);
            }
        }
    }
}
