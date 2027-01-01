use super::*;
use crate::generation::WorldGenerator;
pub(crate) struct Realm {
    pub seed: u64,
    pub end: bool,
}
impl Realm {
    fn biome(&self, x: i32, z: i32) -> &'static str {
        let (bx, bz) = (x * 16 + 8, z * 16 + 8);
        if self.end {
            if i64::from(x) * i64::from(x) + i64::from(z) * i64::from(z) <= 4096 {
                return "the_end";
            }
            return match self.height(bx, bz) {
                ..=0 => "small_end_islands",
                1..=57 => "end_barrens",
                58..=65 => "end_midlands",
                _ => "end_highlands",
            };
        }
        // Seeded cell centers avoid repeating diagonal strips at chunk boundaries.
        let mut closest = i64::MAX;
        let mut biome = "nether_wastes";
        for a in x.div_euclid(8) - 1..=x.div_euclid(8) + 1 {
            for b in z.div_euclid(8) - 1..=z.div_euclid(8) + 1 {
                let mut rng = random(self.seed, 8831, a, b);
                let dx = bx - a * 128 - rng.next_bounded_i32(128);
                let dz = bz - b * 128 - rng.next_bounded_i32(128);
                let dist = i64::from(dx * dx + dz * dz);
                if dist < closest {
                    closest = dist;
                    biome = match rng.next_bounded_i32(5) {
                        0 => "soul_sand_valley",
                        1 => "crimson_forest",
                        2 => "warped_forest",
                        3 => "basalt_deltas",
                        _ => "nether_wastes",
                    }
                }
            }
        }
        biome
    }
    fn height(&self, x: i32, z: i32) -> i32 {
        let (x, z) = (x as f64, z as f64);
        let noise = |scale: f64, salt: i32| {
            let (u, v) = (x / scale, z / scale);
            let (a, b) = (u.floor() as i32, v.floor() as i32);
            let fade = |t: f64| t * t * (3. - 2. * t);
            let (fx, fz) = (fade(u - u.floor()), fade(v - v.floor()));
            let corner = |i, j| random(self.seed, salt, i, j).next_f64() * 2. - 1.;
            let row = |j| corner(a, j) * (1. - fx) + corner(a + 1, j) * fx;
            row(b) * (1. - fz) + row(b + 1) * fz
        };
        let wave = noise(78., 5911) * 18. + noise(27., 8842) * 8. + noise(9., 5432) * 3.;
        if !self.end {
            return 39 + wave as i32;
        }
        let r = x.hypot(z);
        if r < 106. {
            return (65. - (r - 35.).max(0.) * 0.48 + wave * 0.23) as i32;
        }
        if (x - 1168.).hypot(z) < 32. {
            return 68 + (wave * 0.2) as i32;
        }
        if r < 1000. || wave < -1. {
            return -64;
        }
        55 + wave as i32
    }
    fn candidate(&self, k: &'static str, i: i32, j: i32) -> Option<Site> {
        let (spacing, gap, salt) = match k {
            "end_city" if self.end => (20, 11, 10387313),
            "fortress" | "bastion_remnant" if !self.end => (27, 4, 30084232),
            "nether_fossil" if !self.end => (2, 1, 14357921),
            "ruined_portal_nether" if !self.end => (40, 15, 34222645),
            _ => return None,
        };
        let (cx, cz) = spread(self.seed, (k, spacing, gap, salt, 0), i, j);
        let mut rng = random(self.seed, salt, cx, cz);
        let seed = rng.next_bounded_i32(i32::MAX);
        let (x, z) = (cx * 16 + 8, cz * 16 + 8);
        let h = self.height(x, z);
        if match k {
            "end_city" => x as f64 * (x as f64) + z as f64 * (z as f64) < 1048576. || h < 60,
            "fortress" => seed % 5 >= 2 && self.biome(cx, cz) != "basalt_deltas",
            "bastion_remnant" => seed % 5 < 2 || self.biome(cx, cz) == "basalt_deltas",
            "nether_fossil" => self.biome(cx, cz) != "soul_sand_valley" || h < 33,
            _ => h < 33,
        } {
            return None;
        }
        Some(Site {
            kind: k,
            x,
            z,
            y: if k == "fortress" { 62 } else { h },
            seed,
            turn: seed % 4,
            warm: false,
            variant: "",
            style: layout::village::Style::Plains,
        })
    }
    fn near(&self, k: &'static str, p: Vector2<i32>, r: i32) -> Vec<Site> {
        let size = match k {
            "nether_fossil" => 2,
            "end_city" => 20,
            "ruined_portal_nether" => 40,
            _ => 27,
        };
        let mut out = vec![];
        for a in (p.x - r).div_euclid(size)..=(p.x + r).div_euclid(size) {
            for b in (p.z - r).div_euclid(size)..=(p.z + r).div_euclid(size) {
                if let Some(s) = self.candidate(k, a, b) {
                    out.push(s)
                }
            }
        }
        out
    }
}
impl WorldGenerator for Realm {
    fn locate(&self, name: &str, o: Vector2<i32>) -> Option<[i32; 3]> {
        let k = match name {
            "fortress" => "fortress",
            "bastion_remnant" => "bastion_remnant",
            "end_city" => "end_city",
            "nether_fossil" => "nether_fossil",
            "ruined_portal" | "ruined_portal_nether" => "ruined_portal_nether",
            _ => return None,
        };
        self.near(
            k,
            Vector2::new(o.x.div_euclid(16), o.z.div_euclid(16)),
            if k == "nether_fossil" { 32 } else { 180 },
        )
        .into_iter()
        .min_by_key(|s| {
            (i64::from(s.x) - i64::from(o.x)).pow(2) + (i64::from(s.z) - i64::from(o.z)).pow(2)
        })
        .map(|s| [s.x, s.y, s.z])
    }
    fn generate_chunk(&self, p: Vector2<i32>) -> ChunkData {
        let mut blocks = ChunkBlocks::Homogeneous(0);
        let mut land = [Surface {
            y: 0,
            biome: Biome::Plains,
        }; 256];
        let biome = self.biome(p.x, p.z);
        for x in 0..16 {
            for z in 0..16 {
                let (a, b) = (p.x * 16 + x, p.z * 16 + z);
                let h = self.height(a, b);
                land[index(x, z)].y = h;
                let mut put = |y, v: Block| blocks.set_block(at(x, y, z), v.default_state_id);
                if self.end {
                    if h > 0 {
                        for y in (93 - h).min(h - 3)..=h {
                            put(y, Block::END_STONE);
                        }
                    }
                } else {
                    let mut rng = random(self.seed, 3321, a, b);
                    put(0, Block::BEDROCK);
                    for y in 1..=h {
                        let v = match rng.next_bounded_i32(1000) {
                            0 if y < 24 => Block::ANCIENT_DEBRIS,
                            1..=7 => Block::NETHER_QUARTZ_ORE,
                            8..=11 => Block::NETHER_GOLD_ORE,
                            _ if y == h => match biome {
                                "soul_sand_valley" => Block::SOUL_SAND,
                                "crimson_forest" => Block::CRIMSON_NYLIUM,
                                "warped_forest" => Block::WARPED_NYLIUM,
                                "basalt_deltas" => Block::BASALT,
                                _ => Block::NETHERRACK,
                            },
                            _ => Block::NETHERRACK,
                        };
                        put(y, v);
                    }
                    for y in h + 1..=31 {
                        put(y, Block::LAVA);
                    }
                    for y in (112 - h / 4)..127 {
                        put(y, Block::NETHERRACK);
                    }
                    put(127, Block::BEDROCK);
                }
            }
        }
        // Keep flora clear of chunk seams, selecting a reproducible local offset.
        let mut rng = random(self.seed, 441, p.x, p.z);
        for _ in 0..5 {
            let x = 2 + rng.next_bounded_i32(12);
            let z = 2 + rng.next_bounded_i32(12);
            let h = land[index(x, z)].y;
            if h < 32 {
                continue;
            }
            let mut put =
                |u, y, v, block: Block| blocks.set_block(at(u, y, v), block.default_state_id);
            match biome {
                "end_highlands" => {
                    let top = h + 3 + rng.next_bounded_i32(5);
                    let b = Block::CHORUS_PLANT;
                    let id = b
                        .with_property_values(
                            b.default_state_id,
                            &[("up", "true"), ("down", "true")],
                        )
                        .unwrap_or(b.default_state_id);
                    for y in h + 1..top {
                        blocks.set_block(at(x, y, z), id);
                    }
                    blocks.set_block(at(x, top, z), Block::CHORUS_FLOWER.default_state_id);
                }
                "crimson_forest" | "warped_forest" => {
                    let (stem, cap) = if biome == "warped_forest" {
                        (Block::WARPED_STEM, Block::WARPED_WART_BLOCK)
                    } else {
                        (Block::CRIMSON_STEM, Block::NETHER_WART_BLOCK)
                    };
                    let top = h + 4 + rng.next_bounded_i32(5);
                    for y in h + 1..top {
                        put(x, y, z, stem.clone());
                    }
                    for a in -2i32..=2 {
                        for b in -2i32..=2 {
                            if a.abs() + b.abs() > 3 {
                                continue;
                            }
                            put(x + a, top, z + b, cap.clone());
                            if a.abs().max(b.abs()) == 2 {
                                put(
                                    x + a,
                                    top - 1,
                                    z + b,
                                    if rng.next_bounded_i32(6) == 0 {
                                        Block::SHROOMLIGHT
                                    } else {
                                        cap.clone()
                                    },
                                );
                            }
                        }
                    }
                }
                "basalt_deltas" => {
                    for y in h + 1..=h + 1 + rng.next_bounded_i32(5) {
                        put(x, y, z, Block::BASALT);
                    }
                }
                "soul_sand_valley" => {
                    put(x, h + 1, z, Block::SOUL_FIRE);
                }
                _ => {}
            }
        }
        let mut chunk = ChunkData {
            blocks,
            generated_biomes: vec![format!("minecraft:{biome}"); 24],
            generation: Default::default(),
            heightmap: Default::default(),
            position: p,
            dirty: true,
            block_ticks: Default::default(),
            fluid_ticks: Default::default(),
            inhabited_time: std::sync::atomic::AtomicI64::new(0),
        };
        let mut sites = Vec::new();
        if self.end {
            if p.x.abs() <= 4 && p.z.abs() <= 4 {
                sites.push(Site {
                    kind: "arena",
                    x: 0,
                    z: 0,
                    y: 65,
                    seed: 0,
                    turn: 0,
                    warm: false,
                    variant: "",
                    style: layout::village::Style::Plains,
                });
            }
            sites.extend(self.near("end_city", p, 3));
        } else {
            for k in [
                "nether_fossil",
                "ruined_portal_nether",
                "fortress",
                "bastion_remnant",
            ] {
                sites.extend(self.near(k, p, 3));
            }
        }
        for s in sites {
            if (s.x - p.x * 16).abs() <= 64 && (s.z - p.z * 16).abs() <= 64 {
                s.draw(p, &mut chunk.blocks, &land, &mut chunk.generation.markers);
            }
        }
        chunk.heightmap = chunk.wire_heightmaps(0..24);
        chunk
    }
}
