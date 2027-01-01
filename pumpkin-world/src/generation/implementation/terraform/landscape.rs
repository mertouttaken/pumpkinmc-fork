//! Rust adaptation of TerraformGenerator's climate fields, HeightMap.RIVER,
//! terrain blending and shore handlers (Apache-2.0). See THIRD_PARTY/TerraformGenerator.
use super::*;

const SEA: i32 = 62;

pub(super) struct Climate {
    temperature: OpenSimplex,
    moisture: OpenSimplex,
    river: Perlin,
}

impl Climate {
    pub(super) fn new(seed: u64) -> Self {
        Self {
            temperature: OpenSimplex::new(seed.wrapping_mul(2) as u32),
            moisture: OpenSimplex::new(((seed as i64) / 4) as u32),
            river: Perlin::new(seed as u32),
        }
    }

    fn fields(&self, x: i32, z: i32) -> (f64, f64) {
        // Blend two world-space scales. Never sample a clamped neighbor column.
        let field = |n: &OpenSimplex| {
            let p = [f64::from(x) * 0.03, f64::from(z) * 0.03];
            n.get([p[0] / 6., p[1] / 6.]) * 0.8 + n.get(p) * 0.2
        };
        (field(&self.temperature), field(&self.moisture))
    }
}

fn mountain(b: Biome) -> bool {
    use Biome::*;
    matches!(
        b,
        JaggedPeaks
            | FrozenPeaks
            | SnowySlopes
            | StonyPeaks
            | WindsweptHills
            | WindsweptForest
            | WindsweptGravellyHills
            | Grove
    )
}

fn soil(id: u16) -> bool {
    [
        Block::DIRT.default_state_id,
        Block::STONE.default_state_id,
        Block::GRASS_BLOCK.default_state_id,
        Block::SAND.default_state_id,
        Block::SANDSTONE.default_state_id,
        Block::GRAVEL.default_state_id,
        Block::CLAY.default_state_id,
        Block::COARSE_DIRT.default_state_id,
    ]
    .contains(&id)
}

// The world-space noise is continuous at chunk borders. Only replace natural
// crust. Existing sea, ice, fungal islands and swamps retain their own water.
pub(super) fn shape(
    terrain: &Terrain,
    pos: Vector2<i32>,
    b: &mut ChunkBlocks,
    land: &mut [Surface; 256],
) {
    use Biome::*;
    for z in 0..16 {
        for x in 0..16 {
            let cell = &mut land[index(x, z)];
            let y = cell.y;
            if !(SEA - 1..=295).contains(&y) {
                continue;
            }
            let wx = pos.x * 16 + x;
            let wz = pos.z * 16 + z;
            let (heat, wet) = terrain.climate.fields(wx, wz);
            let top = state(b, x, y, z);
            let kind = cell.biome;

            if mountain(kind) && y > 80 {
                let snowy = top == Block::SNOW.default_state_id;
                let ground = y - i32::from(snowy);
                let crust = state(b, x, ground, z);
                if !soil(crust)
                    && ![
                        Block::SNOW_BLOCK.default_state_id,
                        Block::PACKED_ICE.default_state_id,
                    ]
                    .contains(&crust)
                {
                    continue;
                }
                let ridge = (1. - sample(&terrain.core, wx, wz, 0.009, 3).abs() * 2.).max(0.);
                let taper = (f64::from((y - 80).min(296 - y)) / 34.).clamp(0., 1.);
                let lift = (14. * ridge * ridge * taper).round() as i32;
                if lift > 0 {
                    for h in ground..ground + lift {
                        put(
                            b,
                            x,
                            h,
                            z,
                            if h >= ground + lift - 2
                                && crust == Block::GRASS_BLOCK.default_state_id
                            {
                                Block::DIRT
                            } else {
                                Block::STONE
                            },
                        );
                    }
                    b.set_block(at(x, ground + lift, z), crust);
                    if snowy {
                        b.set_block(at(x, y + lift, z), top);
                    }
                    cell.y += lift;
                }
                continue;
            }

            if matches!(kind, Beach | StonyShore | SnowyBeach) && y <= SEA + 5 && soil(top) {
                let stone = kind == StonyShore;
                for depth in 0..4 {
                    if !soil(state(b, x, y - depth, z)) {
                        break;
                    }
                    let block = if stone {
                        if wet > 0.18 {
                            Block::GRAVEL
                        } else {
                            Block::STONE
                        }
                    } else if depth < 2 {
                        Block::SAND
                    } else {
                        Block::SANDSTONE
                    };
                    put(b, x, y - depth, z, block);
                }
                continue;
            }
            if !soil(top)
                || !matches!(
                    kind,
                    Plains
                        | SunflowerPlains
                        | Forest
                        | BirchForest
                        | FlowerForest
                        | Savanna
                        | River
                        | Meadow
                        | Desert
                        | Taiga
                )
            {
                continue;
            }
            if y <= SEA + 18 {
                let depth =
                    (15. - 200. * sample(&terrain.climate.river, wx, wz, 0.005, 5).abs()).max(0.);
                // Taper at high ground and around the origin so the zero crossing
                // of gradient noise does not force a channel through spawn.
                let spawn = ((f64::from(wx).hypot(f64::from(wz)) - 24.) / 32.).clamp(0., 1.);
                let foothill = (f64::from(SEA + 18 - y) / 10.).clamp(0., 1.);
                let bed = (y - (depth * spawn * foothill).round() as i32).max(SEA - 15);
                if bed < y && (bed - 1..=y).all(|h| soil(state(b, x, h, z))) {
                    let flooded = bed < SEA;
                    for h in bed + 1..=y.max(SEA) {
                        put(b, x, h, z, if h <= SEA { Block::WATER } else { Block::AIR });
                    }
                    if flooded {
                        put(
                            b,
                            x,
                            bed,
                            z,
                            if wet > 0.2 {
                                Block::CLAY
                            } else if heat > 0.12 {
                                Block::SAND
                            } else {
                                Block::GRAVEL
                            },
                        );
                        cell.biome = River;
                    } else {
                        b.set_block(at(x, bed, z), top);
                    }
                    cell.y = bed.max(SEA);
                }
            }

            // Keep the original climate family outside temperate lowlands.
            if matches!(cell.biome, Plains | Forest | BirchForest | FlowerForest)
                && top == Block::GRASS_BLOCK.default_state_id
            {
                cell.biome = if wet > 0.32 && heat > 0.05 {
                    FlowerForest
                } else if wet > 0.24 && heat < -0.12 {
                    BirchForest
                } else if wet > 0.22 {
                    Forest
                } else if wet < -0.33 {
                    Plains
                } else {
                    kind
                };
            }
        }
    }
}

pub(super) fn shore_plants(b: &mut ChunkBlocks, land: &[Surface; 256], mut rng: LegacyRand) {
    for z in 1..15 {
        for x in 1..15 {
            let y = land[index(x, z)].y;
            if !(SEA - 1..=SEA + 2).contains(&y) || rng.next_bounded_i32(100) != 0 {
                continue;
            }
            if ![
                Block::SAND.default_state_id,
                Block::GRASS_BLOCK.default_state_id,
                Block::DIRT.default_state_id,
            ]
            .contains(&state(b, x, y, z))
            {
                continue;
            }
            if [(0, 1), (0, -1), (1, 0), (-1, 0)]
                .iter()
                .any(|&(dx, dz)| state(b, x + dx, y, z + dz) == Block::WATER.default_state_id)
            {
                for dy in 1..=2 + rng.next_bounded_i32(2) {
                    if state(b, x, y + dy, z) != 0 {
                        break;
                    }
                    put(b, x, y + dy, z, Block::SUGAR_CANE);
                }
            }
        }
    }
}
