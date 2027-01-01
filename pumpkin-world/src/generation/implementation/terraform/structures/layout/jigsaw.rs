//! Seeded connector expansion for local procedural pieces.
use super::*;
// Each rotated piece has a named input, weighted selection and ordered outputs.
// All footprints are a single cell. A terminal piece closes exhausted branches.
#[derive(Clone, Copy)]
struct Piece {
    input: &'static str,
    weight: i32,
    outputs: &'static [(i32, i32)],
}
const CROSS: &[(i32, i32)] = &[(1, 0), (-1, 0), (0, 1), (0, -1)];
const POOL: [Piece; 4] = [
    Piece {
        input: "room",
        weight: 6,
        outputs: CROSS,
    },
    Piece {
        input: "room",
        weight: 3,
        outputs: &[(1, 0), (0, 1)],
    },
    Piece {
        input: "room",
        weight: 3,
        outputs: &[(1, 0)],
    },
    Piece {
        input: "terminal",
        weight: 1,
        outputs: &[],
    },
];
fn select(rng: &mut LegacyRand, name: &str) -> Piece {
    let weights = POOL
        .iter()
        .filter(|v| v.input == name)
        .map(|v| v.weight)
        .sum::<i32>();
    if weights == 0 {
        return POOL[3];
    }
    let mut roll = rng.next_bounded_i32(weights);
    for piece in POOL {
        if piece.input == name {
            roll -= piece.weight;
            if roll < 0 {
                return piece;
            }
        }
    }
    POOL[3]
}
pub(super) fn pieces(seed: i32) -> Vec<(i32, i32, i32, i32)> {
    let mut rng = LegacyRand::from_seed(seed as u64);
    let mut plan = vec![(0, 0, 0, 0)];
    let mut pending = std::collections::VecDeque::from([(0, 0, 1, 0, 0, POOL[0])]);
    while let Some((x, z, fx, fz, depth, piece)) = pending.pop_front() {
        for &(forward, right) in piece.outputs {
            let (dx, dz): (i32, i32) = (forward * fx - right * fz, forward * fz + right * fx);
            let (a, b) = (x + dx, z + dz);
            if a.abs() > 2
                || b.abs() > 2
                || plan.len() >= 19
                || plan.iter().any(|&(u, v, _, _)| u == a && v == b)
            {
                continue;
            }
            let child = select(&mut rng, if depth >= 3 { "terminal" } else { "room" });
            plan.push((a, b, dx, dz));
            pending.push_back((a, b, dx, dz, depth + 1, child));
        }
    }
    plan
}
#[derive(Clone, Copy)]
pub(super) struct Plot {
    pub x: i32,
    pub z: i32,
    pub side: i32,
    pub lane: i32,
}
// Pick a weighted road socket, align the house entrance opposite the socket
// and reserve the entire roof envelope before emitting any blocks.
pub(super) fn streets(seed: i32, count: usize) -> Vec<Plot> {
    let mut rng = random(seed as u64, 3179, 0, 0);
    let mut sockets = Vec::new();
    for side in [-1, 1] {
        for x in [-23, -8, 8, 23] {
            sockets.push((x, side, 0, 4));
            sockets.push((x, side, 18, 1));
        }
    }
    let mut out: Vec<Plot> = Vec::new();
    while !sockets.is_empty() && out.len() < count {
        let mut roll = rng.next_bounded_i32(sockets.iter().map(|s| s.3).sum());
        let i = sockets
            .iter()
            .position(|s| {
                roll -= s.3;
                roll < 0
            })
            .unwrap();
        let (anchor, side, lane, _) = sockets.swap_remove(i);
        let x = anchor + rng.next_bounded_i32(3) - 1;
        let z = side
            * if lane == 0 {
                9 + rng.next_bounded_i32(3)
            } else {
                25 + rng.next_bounded_i32(2)
            };
        if out
            .iter()
            .any(|p| (x - p.x).abs() < 13 && (z - p.z).abs() < 13)
        {
            continue;
        }
        out.push(Plot { x, z, side, lane });
    }
    out
}
