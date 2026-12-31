use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap},
};

use pumpkin_data::block::Block;
use pumpkin_util::math::{position::BlockPos, vector3::Vector3};
use pumpkin_world::block::registry::{collision_shapes, get_block_id_by_state_id};

use crate::world::World;

use super::loaded_state;

#[derive(Clone, Copy)]
struct Node {
    pos: BlockPos,
    g: i32,
    parent: Option<usize>,
}

fn heuristic(a: BlockPos, b: BlockPos) -> i32 {
    let dx = (a.0.x - b.0.x).abs();
    let dy = (a.0.y - b.0.y).abs();
    let dz = (a.0.z - b.0.z).abs();
    // Weighted Manhattan + vertical cost (scaled by 10 for integer precision).
    (dx + dz) * 10 + dy * 14
}

fn is_hazard(state_id: u16) -> bool {
    if state_id == 0 {
        return false;
    }
    let Some(block_id) = get_block_id_by_state_id(state_id) else {
        return false;
    };
    block_id == Block::LAVA.id
        || block_id == Block::FIRE.id
        || block_id == Block::SOUL_FIRE.id
        || block_id == Block::CACTUS.id
        || block_id == Block::MAGMA_BLOCK.id
        || block_id == Block::SWEET_BERRY_BUSH.id
        || block_id == Block::CAMPFIRE.id
        || block_id == Block::SOUL_CAMPFIRE.id
}

fn is_passable_state(state_id: u16) -> bool {
    state_id == 0 || collision_shapes(state_id).unwrap_or_default().is_empty()
}

async fn is_standable(world: &World, pos: BlockPos, can_climb: bool) -> Option<i32> {
    // All three samples share one X/Z column. Release the read guard before
    // probing adjacent chunks for climbable walls.
    let (key, relative) = pos.chunk_and_chunk_relative_position();
    let chunk = world.level.try_get_chunk(key)?.value().clone();
    let guard = chunk.read().await;
    let feet = guard.blocks.get_block(relative.into())?;
    let head = guard
        .blocks
        .get_block(pos.up().chunk_and_chunk_relative_position().1.into())?;
    if !is_passable_state(feet) || !is_passable_state(head) {
        return None;
    }
    if is_hazard(feet) || is_hazard(head) {
        return None;
    }
    let below = guard
        .blocks
        .get_block(pos.down().chunk_and_chunk_relative_position().1.into())?;
    drop(guard);
    if is_hazard(below) {
        return None;
    }
    if !is_passable_state(below) {
        return Some(0);
    }
    // Spiders can cling to any adjacent solid wall.
    if can_climb {
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            if let Some(side) = loaded_state(world, pos.offset(Vector3::new(dx, 0, dz))).await
                && !is_passable_state(side)
            {
                return Some(4);
            }
        }
    }
    None
}

/// Bounded 3D A* pathfinder for ground and wall-climbing mobs.
/// Never loads unloaded chunks and caps node expansions to preserve tick budget.
pub async fn find_path(
    world: &World,
    start: BlockPos,
    goal: BlockPos,
    can_climb: bool,
    max_expansions: usize,
) -> Option<Vec<BlockPos>> {
    if start == goal {
        return Some(Vec::new());
    }
    if (start.0.x - goal.0.x).abs() + (start.0.z - goal.0.z).abs() > 48 {
        return None;
    }

    let mut nodes: Vec<Node> = Vec::with_capacity(max_expansions.min(192));
    let mut visited: HashMap<BlockPos, usize> = HashMap::with_capacity(max_expansions.min(192));
    let mut open: BinaryHeap<Reverse<(i32, usize)>> = BinaryHeap::new();

    nodes.push(Node {
        pos: start,
        g: 0,
        parent: None,
    });
    visited.insert(start, 0);
    open.push(Reverse((heuristic(start, goal), 0)));

    let mut best_idx = 0usize;
    let mut best_h = heuristic(start, goal);
    let mut expansions = 0usize;

    const CARDINALS: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    const DIAGONALS: [(i32, i32); 4] = [(1, 1), (1, -1), (-1, 1), (-1, -1)];

    while let Some(Reverse((_, idx))) = open.pop() {
        let cur = nodes[idx];
        let cur_h = heuristic(cur.pos, goal);
        if cur_h < best_h {
            best_h = cur_h;
            best_idx = idx;
        }
        if cur.pos == goal || cur_h <= 14 {
            best_idx = idx;
            break;
        }
        expansions += 1;
        if expansions >= max_expansions {
            break;
        }

        // Cardinal moves: flat, step up (+1 or +2 if climbing), or drop down (-1..-3)
        for (dx, dz) in CARDINALS {
            let max_up = if can_climb { 2 } else { 1 };
            let mut found = None;
            for dy in [0, 1, -1, -2, -3] {
                if dy > max_up {
                    continue;
                }
                let cand = cur.pos.offset(Vector3::new(dx, dy, dz));
                if let Some(extra) = is_standable(world, cand, can_climb).await {
                    // When stepping up, ensure headroom above current position.
                    if dy > 0 {
                        let Some(above_cur) =
                            loaded_state(world, cur.pos.offset(Vector3::new(0, 2, 0))).await
                        else {
                            continue;
                        };
                        if !is_passable_state(above_cur) {
                            continue;
                        }
                    }
                    found = Some((cand, 10 + extra + dy.abs() * 3));
                    break;
                }
            }
            if let Some((next_pos, step_cost)) = found {
                let next_g = cur.g + step_cost;
                if let Some(&existing_idx) = visited.get(&next_pos) {
                    if next_g < nodes[existing_idx].g {
                        nodes[existing_idx].g = next_g;
                        nodes[existing_idx].parent = Some(idx);
                        open.push(Reverse((next_g + heuristic(next_pos, goal), existing_idx)));
                    }
                } else {
                    let next_idx = nodes.len();
                    nodes.push(Node {
                        pos: next_pos,
                        g: next_g,
                        parent: Some(idx),
                    });
                    visited.insert(next_pos, next_idx);
                    open.push(Reverse((next_g + heuristic(next_pos, goal), next_idx)));
                }
            }
        }

        // Diagonal flat moves (only if both cardinal corners are passable to prevent corner clipping)
        for (dx, dz) in DIAGONALS {
            let side_a = cur.pos.offset(Vector3::new(dx, 0, 0));
            let side_b = cur.pos.offset(Vector3::new(0, 0, dz));
            let (Some(sa), Some(sb)) = (
                loaded_state(world, side_a).await,
                loaded_state(world, side_b).await,
            ) else {
                continue;
            };
            if !is_passable_state(sa) || !is_passable_state(sb) {
                continue;
            }
            let cand = cur.pos.offset(Vector3::new(dx, 0, dz));
            if let Some(extra) = is_standable(world, cand, can_climb).await {
                let next_g = cur.g + 14 + extra;
                if let Some(&existing_idx) = visited.get(&cand) {
                    if next_g < nodes[existing_idx].g {
                        nodes[existing_idx].g = next_g;
                        nodes[existing_idx].parent = Some(idx);
                        open.push(Reverse((next_g + heuristic(cand, goal), existing_idx)));
                    }
                } else {
                    let next_idx = nodes.len();
                    nodes.push(Node {
                        pos: cand,
                        g: next_g,
                        parent: Some(idx),
                    });
                    visited.insert(cand, next_idx);
                    open.push(Reverse((next_g + heuristic(cand, goal), next_idx)));
                }
            }
        }
    }

    if best_idx == 0 {
        return None;
    }
    let mut path = Vec::new();
    let mut cur = Some(best_idx);
    while let Some(i) = cur {
        let node = nodes[i];
        if node.parent.is_some() {
            path.push(node.pos);
        }
        cur = node.parent;
    }
    path.reverse();
    Some(path)
}

async fn is_3d_passable(world: &World, pos: BlockPos, aquatic: bool) -> bool {
    let Some(state) = loaded_state(world, pos).await else {
        return false;
    };
    if aquatic {
        return get_block_id_by_state_id(state) == Some(Block::WATER.id);
    }
    is_passable_state(state) && !is_hazard(state)
}

/// Bounded 3D voxel A* pathfinder for flying (air) and aquatic (water) mobs.
/// Navigates cleanly around cave walls, pillars, and ceilings within `max_expansions`.
pub async fn find_path_3d(
    world: &World,
    start: BlockPos,
    goal: BlockPos,
    aquatic: bool,
    max_expansions: usize,
) -> Option<Vec<BlockPos>> {
    if start == goal {
        return Some(Vec::new());
    }
    let manhattan =
        (start.0.x - goal.0.x).abs() + (start.0.y - goal.0.y).abs() + (start.0.z - goal.0.z).abs();
    if manhattan > 56 {
        return None;
    }

    let mut nodes: Vec<Node> = Vec::with_capacity(max_expansions.min(192));
    let mut visited: HashMap<BlockPos, usize> = HashMap::with_capacity(max_expansions.min(192));
    let mut open: BinaryHeap<Reverse<(i32, usize)>> = BinaryHeap::new();

    nodes.push(Node {
        pos: start,
        g: 0,
        parent: None,
    });
    visited.insert(start, 0);
    open.push(Reverse((heuristic(start, goal), 0)));

    let mut best_idx = 0usize;
    let mut best_h = heuristic(start, goal);
    let mut expansions = 0usize;

    const DIRS_6: [(i32, i32, i32); 6] = [
        (1, 0, 0),
        (-1, 0, 0),
        (0, 1, 0),
        (0, -1, 0),
        (0, 0, 1),
        (0, 0, -1),
    ];

    while let Some(Reverse((_, idx))) = open.pop() {
        let cur = nodes[idx];
        let cur_h = heuristic(cur.pos, goal);
        if cur_h < best_h {
            best_h = cur_h;
            best_idx = idx;
        }
        if cur.pos == goal || cur_h <= 14 {
            best_idx = idx;
            break;
        }
        expansions += 1;
        if expansions >= max_expansions {
            break;
        }

        for (dx, dy, dz) in DIRS_6 {
            let cand = cur.pos.offset(Vector3::new(dx, dy, dz));
            if !is_3d_passable(world, cand, aquatic).await {
                continue;
            }
            let next_g = cur.g + if dy != 0 { 11 } else { 10 };
            if let Some(&existing_idx) = visited.get(&cand) {
                if next_g < nodes[existing_idx].g {
                    nodes[existing_idx].g = next_g;
                    nodes[existing_idx].parent = Some(idx);
                    open.push(Reverse((next_g + heuristic(cand, goal), existing_idx)));
                }
            } else {
                let next_idx = nodes.len();
                nodes.push(Node {
                    pos: cand,
                    g: next_g,
                    parent: Some(idx),
                });
                visited.insert(cand, next_idx);
                open.push(Reverse((next_g + heuristic(cand, goal), next_idx)));
            }
        }
    }

    if best_idx == 0 {
        return None;
    }
    let mut path = Vec::new();
    let mut cur = Some(best_idx);
    while let Some(i) = cur {
        let node = nodes[i];
        if node.parent.is_some() {
            path.push(node.pos);
        }
        cur = node.parent;
    }
    path.reverse();
    Some(path)
}
