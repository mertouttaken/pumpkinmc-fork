//! Adapted from TerraformGenerator AmethystGeodePopulator (Apache-2.0).
//! Keep the radius-seven shape inside the chunk and never displace fluids.
use super::*;

pub(super) fn populate(seed: u64, pos: Vector2<i32>, b: &mut ChunkBlocks, land: &[Surface; 256]) {
    let mut rng = random(seed, 0x61e0de, pos.x, pos.z);
    if rng.next_bounded_i32(10000) >= 500 {
        return;
    }
    let x = 7 + rng.next_bounded_i32(2);
    let z = 7 + rng.next_bounded_i32(2);
    let ceiling = (land[index(x, z)].y - 15).min(70);
    if ceiling < 14 {
        return;
    }
    let y = 14 + rng.next_bounded_i32(ceiling - 13);
    let rock = |id| {
        [
            Block::STONE.default_state_id,
            Block::DEEPSLATE.default_state_id,
            Block::TUFF.default_state_id,
        ]
        .contains(&id)
    };
    if !rock(state(b, x, y, z)) {
        return;
    }
    let noise = OpenSimplex::new(rng.next_bounded_i32(9999) as u32);
    let mut shell = Vec::new();
    for a in x - 7..=x + 7 {
        for c in z - 7..=z + 7 {
            let d = (a - x).pow(2) + (c - z).pow(2);
            let top = land[index(a, c)].y - 2;
            for h in y - 7..=(y + 7).min(top) {
                let d2 = f64::from(d + (h - y).pow(2));
                if d2 > 49. * 1.4 || !rock(state(b, a, h, c)) {
                    continue;
                }
                let n = noise.get([
                    f64::from(pos.x * 16 + a) * 0.09,
                    f64::from(h) * 0.09,
                    f64::from(pos.z * 16 + c) * 0.09,
                ]);
                let scale = 1. + 0.4 * n.clamp(-1., 1.);
                let block = if d2 <= 3.7 * 3.7 * scale {
                    Block::CAVE_AIR
                } else if d2 <= 4.8 * 4.8 * scale {
                    shell.push((a, h, c));
                    if rng.next_bool() {
                        Block::AMETHYST_BLOCK
                    } else {
                        Block::BUDDING_AMETHYST
                    }
                } else if d2 <= 36. * scale {
                    Block::CALCITE
                } else if d2 <= 49. * scale {
                    Block::SMOOTH_BASALT
                } else {
                    continue;
                };
                put(b, a, h, c, block);
            }
        }
    }
    // Orient crystals away from their backing block after the entire cavity is carved.
    for (a, h, c) in shell {
        for (dx, dy, dz, face) in [
            (1, 0, 0, "east"),
            (-1, 0, 0, "west"),
            (0, 1, 0, "up"),
            (0, -1, 0, "down"),
            (0, 0, 1, "south"),
            (0, 0, -1, "north"),
        ] {
            let (u, v, w) = (a + dx, h + dy, c + dz);
            if ![0, Block::CAVE_AIR.default_state_id].contains(&state(b, u, v, w))
                || rng.next_bounded_i32(6) == 0
                || rng.next_bounded_i32(6) != 0
            {
                continue;
            }
            let crystal = Block::AMETHYST_CLUSTER;
            if let Some(id) =
                crystal.with_property_values(crystal.default_state_id, &[("facing", face)])
            {
                b.set_block(at(u, v, w), id);
            }
        }
    }
}
