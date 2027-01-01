//! Seeded connector expansion for local procedural pieces.
use super::*;
// Snap room sockets on a nine-block grid. Plan before clipping to chunks.
pub(super) fn pieces(seed: i32) -> Vec<(i32, i32, i32, i32)> {
    let mut rng = LegacyRand::from_seed(seed as u64);
    let mut plan = vec![(0, 0, 0, 0)];
    let mut i = 0;
    while i < plan.len() && plan.len() < 19 {
        let (x, z, _, _) = plan[i];
        i += 1;
        for (dx, dz) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
            let (a, b) = (x + dx, z + dz);
            if a.abs() > 2
                || plan.len() >= 19
                || b.abs() > 2
                || plan.iter().any(|&(u, v, _, _)| u == a && v == b)
                || (i > 1 && rng.next_bounded_i32(5) == 0)
            {
                continue;
            }
            plan.push((a, b, dx, dz));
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
