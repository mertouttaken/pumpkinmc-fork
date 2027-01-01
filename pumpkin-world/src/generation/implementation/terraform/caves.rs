//! Apache-2.0 adaptation of Hex27/TerraformGenerator's CheeseCave, NoiseRavine,
//! NoiseCaveRegistry and cave cluster decorators. See THIRD_PARTY/TerraformGenerator.
use super::*;

pub(super) struct Caves {
    cheese: OpenSimplex,
    ravine: OpenSimplex,
    barrier: OpenSimplex,
    lush: OpenSimplex,
}

#[derive(Clone, Copy)]
struct Density {
    cave: f64,
    ravine: f64,
}

impl Density {
    fn blend(self, rhs: Self, t: f64) -> Self {
        Self {
            cave: self.cave + (rhs.cave - self.cave) * t,
            ravine: self.ravine + (rhs.ravine - self.ravine) * t,
        }
    }
}

fn rock(id: u16) -> bool {
    id == Block::STONE.default_state_id
        || id == Block::DEEPSLATE.default_state_id
        || id == Block::TUFF.default_state_id
}
fn air(id: u16) -> bool {
    id == 0 || id == Block::CAVE_AIR.default_state_id
}

impl Caves {
    pub(super) fn new(seed: u64) -> Self {
        Self {
            cheese: OpenSimplex::new(seed.wrapping_add(723891) as u32),
            ravine: OpenSimplex::new(random(seed, 458930, 16328, 54981).next_i32() as u32),
            barrier: OpenSimplex::new(seed.wrapping_mul(5) as u32),
            lush: OpenSimplex::new(seed.wrapping_add(59213) as u32),
        }
    }

    fn density(&self, x: i32, y: i32, z: i32) -> Density {
        let (x, y, z) = (f64::from(x), f64::from(y), f64::from(z));
        let field = |n: &OpenSimplex, p: [f64; 3], octaves: i32| {
            let mut sum = 0.;
            let mut f = 1.;
            let mut weight = 0.;
            for _ in 0..octaves {
                sum += n.get(p.map(|v| v * f)) / f;
                weight += 1. / f;
                f *= 2.;
            }
            sum / weight
        };
        Density {
            cave: field(&self.cheese, [x * 0.015, y * 0.03, z * 0.015], 2),
            ravine: field(&self.ravine, [x * 0.021, y * 0.0028, z * 0.021], 3),
        }
    }

    pub(super) fn carve(&self, pos: Vector2<i32>, b: &mut ChunkBlocks, land: &mut [Surface; 256]) {
        let ox = pos.x * 16;
        let oz = pos.z * 16;
        let top = land.iter().map(|s| s.y).max().unwrap_or(-65);
        if top < -58 {
            return;
        }
        // World-aligned 4-block lattice. Boundary samples are identical in
        // neighboring chunks, including across the negative axes.
        let layers = ((top + 64) / 4 + 2) as usize;
        let grid: Vec<[Density; 25]> = (0..layers)
            .map(|i| {
                std::array::from_fn(|j| {
                    self.density(
                        ox + (j % 5) as i32 * 4,
                        i as i32 * 4 - 64,
                        oz + (j / 5) as i32 * 4,
                    )
                })
            })
            .collect();
        for z in 0..16 {
            for x in 0..16 {
                let cell = &mut land[index(x, z)];
                let top = cell.y;
                if top < -58 {
                    continue;
                }
                let (wx, wz) = (ox + x, oz + z);
                let offset = (z / 4 * 5 + x / 4) as usize;
                let fx = f64::from(x % 4) * 0.25;
                let fz = f64::from(z % 4) * 0.25;
                let slice = |g: &[Density; 25]| {
                    g[offset]
                        .blend(g[offset + 1], fx)
                        .blend(g[offset + 5].blend(g[offset + 6], fx), fz)
                };
                let dist = (wx.rem_euclid(512) - 320).pow(2) + (wz.rem_euclid(512) - 320).pow(2);
                let suppression = 0.5 + 0.5 * (f64::from(dist) / 40000.).min(1.);
                let fuzz = 3.
                    * self
                        .barrier
                        .get([f64::from(wx) * 0.01, f64::from(wz) * 0.01])
                        .clamp(-1., 1.);
                let sea = (f64::from(top - 63) / (5. + fuzz)).clamp(0., 1.);
                // For water columns the natural floor, not sea level, sets the roof.
                let roof = if state(b, x, top, z) == Block::WATER.default_state_id {
                    (-59..top)
                        .rev()
                        .find(|&h| {
                            !get_state_by_state_id(state(b, x, h, z))
                                .is_some_and(|s| s.is_liquid || s.air)
                        })
                        .unwrap_or(-59)
                } else {
                    top
                };
                let mut lower = slice(&grid[1]);
                for k in 1..layers - 1 {
                    let upper = slice(&grid[k + 1]);
                    for sub in 0..4 {
                        let y = k as i32 * 4 - 64 + sub;
                        if y < -58 || y > top {
                            continue;
                        }
                        let n = lower.blend(upper, f64::from(sub) * 0.25);
                        let depth = top - y;
                        let cave = n.cave < 0.
                            && n.cave
                                * suppression
                                * (f64::from(roof - y - 5) / (10. + fuzz)).clamp(0., 1.)
                                * (f64::from(y + 59) / (20. + fuzz)).clamp(0., 1.)
                                <= -0.3;
                        let ravine = sea > 0.
                            && depth < 50
                            && n.ravine < -0.55
                            && n.ravine * sea * 0.5885 * f64::from(51 - depth).ln() <= -1.3;
                        if !cave && !ravine {
                            continue;
                        }
                        let id = state(b, x, y, z);
                        if !(rock(id)
                            || ravine
                                && [
                                    Block::DIRT.default_state_id,
                                    Block::GRASS_BLOCK.default_state_id,
                                    Block::COARSE_DIRT.default_state_id,
                                ]
                                .contains(&id))
                        {
                            continue;
                        }
                        // Existing aquifers, ore blocks and bedrock are never carved.
                        if y < 319
                            && get_state_by_state_id(state(b, x, y + 1, z))
                                .is_some_and(|s| s.is_liquid)
                        {
                            continue;
                        }
                        put(b, x, y, z, Block::CAVE_AIR);
                    }
                    lower = upper;
                }
                while cell.y >= -58 && air(state(b, x, cell.y, z)) {
                    cell.y -= 1;
                }
            }
        }
    }

    pub(super) fn decorate(
        &self,
        seed: u64,
        pos: Vector2<i32>,
        b: &mut ChunkBlocks,
        land: &[Surface; 256],
        proto: &ProtoChunk<'_>,
    ) {
        let mut rng = random(seed, 5902907, pos.x, pos.z);
        let cx = pos.x.div_euclid(4);
        let cz = pos.z.div_euclid(4);
        let mut zone = random(seed, 5902907, cx, cz);
        let center = (
            cx * 64 + 21 + zone.next_bounded_i32(23),
            cz * 64 + 21 + zone.next_bounded_i32(23),
        );
        let radius = 5 + zone.next_bounded_i32(7);
        for x in 0..16 {
            for z in 0..16 {
                let wx = pos.x * 16 + x;
                let wz = pos.z * 16 + z;
                let drip = (wx - center.0).pow(2) + (wz - center.1).pow(2) <= radius * radius;
                let lush = self
                    .lush
                    .get([f64::from(wx) * 0.018, f64::from(wz) * 0.018])
                    > 0.43;
                let max = (land[index(x, z)].y - 6).min(100);
                for y in -57..=max {
                    if !air(state(b, x, y, z)) {
                        continue;
                    }
                    let floor = rock(state(b, x, y - 1, z));
                    let ceiling = rock(state(b, x, y + 1, z));
                    if !floor && !ceiling {
                        continue;
                    }
                    let biome = proto.get_biome(&Vector3::new(wx >> 2, y >> 2, wz >> 2));
                    if biome == Biome::DeepDark {
                        continue;
                    }
                    let wet = biome == Biome::LushCaves || lush && biome != Biome::DripstoneCaves;
                    if wet && floor && air(state(b, x, y + 1, z)) {
                        // Only fill enclosed depressions. No fluid source on an open edge.
                        let pool = y < 40
                            && x > 0
                            && x < 15
                            && z > 0
                            && z < 15
                            && rng.next_bounded_i32(5) == 0
                            && [(1, 0), (-1, 0), (0, 1), (0, -1)]
                                .iter()
                                .all(|&(dx, dz)| rock(state(b, x + dx, y - 1, z + dz)))
                            && rock(state(b, x, y - 2, z));
                        if pool {
                            put(b, x, y - 2, z, Block::CLAY);
                            put(b, x, y - 1, z, Block::WATER);
                        } else {
                            put(b, x, y - 1, z, Block::MOSS_BLOCK);
                            match rng.next_bounded_i32(15) {
                                0 => put(b, x, y, z, Block::AZALEA),
                                1..=3 => put(b, x, y, z, Block::MOSS_CARPET),
                                4..=5 => put(b, x, y, z, Block::SHORT_GRASS),
                                _ => {}
                            }
                        }
                    } else if wet && ceiling && rng.next_bounded_i32(9) == 0 {
                        put(b, x, y + 1, z, Block::MOSS_BLOCK);
                        put(b, x, y, z, Block::SPORE_BLOSSOM);
                    } else if (drip || biome == Biome::DripstoneCaves)
                        && !wet
                        && rng.next_bounded_i32(7) == 0
                    {
                        let (dir, base) = if floor {
                            ("up", y - 1)
                        } else {
                            ("down", y + 1)
                        };
                        let spike = Block::POINTED_DRIPSTONE;
                        if let Some(id) = spike.with_property_values(
                            spike.default_state_id,
                            &[("vertical_direction", dir), ("thickness", "tip")],
                        ) {
                            put(b, x, base, z, Block::DRIPSTONE_BLOCK);
                            b.set_block(at(x, y, z), id);
                        }
                    }
                }
            }
        }
    }
}
