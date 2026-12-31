//! Loaded-only neighborhoods shared by full chunk packets and light updates.
use super::{BlockPos, ChunkData, SyncChunk, Vector2, World};
use pumpkin_protocol::client::play::ChunkLightNeighbors;
use tokio::sync::OwnedRwLockReadGuard;

// Sorted by (x,z), the same lock order as commit_block_group.
const OFFSETS: [(i32, i32); 9] = [
    (-1, -1),
    (-1, 0),
    (-1, 1),
    (0, -1),
    (0, 0),
    (0, 1),
    (1, -1),
    (1, 0),
    (1, 1),
];

pub(crate) struct Neighborhood([Option<SyncChunk>; 9]);
pub(crate) struct LightGuards([Option<OwnedRwLockReadGuard<ChunkData>>; 9]);

impl Neighborhood {
    pub(super) fn mask(&self) -> u16 {
        self.0
            .iter()
            .enumerate()
            .fold(0, |mask, (i, c)| mask | (u16::from(c.is_some()) << i))
    }

    pub(crate) async fn read(self) -> LightGuards {
        let mut guards = LightGuards(Default::default());
        for (i, chunk) in self.0.into_iter().enumerate() {
            if let Some(chunk) = chunk {
                guards.0[i] = Some(chunk.read_owned().await);
            }
        }
        guards
    }
}

impl LightGuards {
    pub(crate) fn parts(&self) -> (&ChunkData, ChunkLightNeighbors<'_>) {
        let [nw, w, sw, n, c, s, ne, e, se] = &self.0;
        (
            c.as_deref().expect("center supplied by caller"),
            ChunkLightNeighbors {
                northwest: nw.as_deref(),
                west: w.as_deref(),
                southwest: sw.as_deref(),
                north: n.as_deref(),
                south: s.as_deref(),
                northeast: ne.as_deref(),
                east: e.as_deref(),
                southeast: se.as_deref(),
            },
        )
    }
}

impl World {
    pub(crate) fn light_neighborhood(&self, pos: Vector2<i32>, center: &SyncChunk) -> Neighborhood {
        // Collect handles without retaining DashMap references across awaits.
        let mut masks = self.light_masks.lock().unwrap_or_else(|e| e.into_inner());
        let region = Neighborhood(OFFSETS.map(|(x, z)| {
            if (x, z) == (0, 0) {
                return Some(center.clone());
            }
            self.level
                .loaded_chunks
                .get(&Vector2::new(pos.x + x, pos.z + z))
                .map(|c| c.value().clone())
        }));
        masks.insert(pos, region.mask());
        region
    }

    pub(super) async fn mark_light_change(&self, p: BlockPos) {
        let (center, _) = p.chunk_and_chunk_relative_position();
        let gap = |v: i32, step| match step {
            -1 => v.rem_euclid(16) + 1,
            1 => 16 - v.rem_euclid(16),
            _ => 0,
        };
        let mut affected = [center; 9];
        let mut len = 0usize;
        for (x, z) in OFFSETS {
            if gap(p.0.x, x) + gap(p.0.z, z) > 14 {
                continue;
            }
            let pos = Vector2::new(center.x + x, center.z + z);
            if pos == center || self.level.loaded_chunks.contains_key(&pos) {
                affected[len] = pos;
                len += 1;
            }
        }
        let affected = &affected[..len];
        self.invalidate_chunk_caches(affected);
        self.unsent_light_chunks
            .lock()
            .await
            .extend(affected.iter().copied());
    }

    // A neighbor may arrive after the first packet, or leave without a block
    // edit. Only refresh already sampled chunks where the loaded mask changed.
    pub(super) async fn refresh_light_borders(&self) {
        let changes = self.level.take_light_changes();
        if changes.is_empty() {
            return;
        }
        let mut dirty = std::collections::HashSet::new();
        {
            let mut masks = self.light_masks.lock().unwrap_or_else(|e| e.into_inner());
            for changed in changes {
                let loaded = self.level.loaded_chunks.contains_key(&changed);
                if !loaded {
                    masks.remove(&changed);
                }
                for (i, (dx, dz)) in OFFSETS.into_iter().enumerate() {
                    if (dx, dz) == (0, 0) {
                        continue;
                    }
                    let pos = Vector2::new(changed.x - dx, changed.z - dz);
                    if let Some(mask) = masks.get_mut(&pos) {
                        let bit = 1u16 << i;
                        if (*mask & bit != 0) != loaded {
                            *mask ^= bit;
                            dirty.insert(pos);
                        }
                    }
                }
            }
        }
        if !dirty.is_empty() {
            self.invalidate_chunk_caches_iter(dirty.iter().copied());
            self.unsent_light_chunks.lock().await.extend(dirty);
        }
    }
}
