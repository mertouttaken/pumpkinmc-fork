use super::*;
impl Brush<'_> {
    pub(super) fn shipwreck(&mut self) {
        let hull = match self.s.seed % 3 {
            0 => Block::OAK_PLANKS,
            1 => Block::SPRUCE_PLANKS,
            _ => Block::DARK_OAK_PLANKS,
        };
        let broken = self.variant(18, 2, 3);
        let start = if broken == 1 { -3 } else { -13 };
        let end = if broken == 2 { 4 } else { 13 };
        for z in start..=end {
            let width = if z < -8 {
                (14 + z).min(4)
            } else if z > 10 {
                3
            } else {
                4
            };
            let deck = if z > 6 { 5 } else { 3 };
            for x in -width..=width {
                for y in 0..=deck {
                    if y == 0 && x == 0 {
                        self.set(x, y, z, Block::SPRUCE_LOG);
                        continue;
                    }
                    let edge = width - (3 - y).max(0) / 2;
                    if x.abs() > edge {
                        continue;
                    }
                    if x.abs() == edge || y == 0 || y == deck || z == 13 || z == -13 {
                        if y > 0 && self.variant(x + z * 9, y, 16) == 0 {
                            continue;
                        }
                        self.set(x, y, z, hull.clone());
                    } else {
                        self.set(
                            x,
                            y,
                            z,
                            if self.s.y + y <= 62 {
                                Block::WATER
                            } else {
                                Block::AIR
                            },
                        );
                    }
                }
            }
            if z % 4 == 0 {
                for x in [-width, width] {
                    self.fill([x, 2, z], [x, deck + 1, z], Block::SPRUCE_LOG);
                }
            }
        }
        if broken != 1 {
            self.set(0, 0, -7, hull.clone());
            self.chest(0, 1, -7, 2, "ship_supply");
        }
        self.set(-2, 0, 1, hull.clone());
        self.chest(-2, 1, 1, 1, "ship_map");
        if broken != 2 {
            self.set(1, 0, 9, hull.clone());
            self.chest(1, 1, 9, 0, "ship_treasure");
        }
        for z in [-1, 7] {
            if z > end {
                continue;
            }
            self.fill([0, 1, z], [0, 9, z], Block::SPRUCE_LOG);
            self.fill([-3, 8, z], [3, 8, z], Block::SPRUCE_LOG);
        }
        for z in [-5, 3, 10] {
            if z < start || z > end {
                continue;
            }
            let deck = if z > 6 { 5 } else { 3 };
            self.fill(
                [0, deck, z],
                [1, deck, z + 1],
                if self.s.y + deck <= 62 {
                    Block::WATER
                } else {
                    Block::AIR
                },
            );
        }
    }
    pub(super) fn ocean_ruins(&mut self) {
        for (x, z, r) in [(0, 0, 5), (-11, 6, 3), (9, -10, 3)] {
            if x != 0 && self.variant(x, z, 4) == 0 {
                continue;
            }
            let base = if self.s.warm {
                Block::SANDSTONE
            } else {
                Block::STONE_BRICKS
            };
            self.platform(x, z, r, r, base.clone());
            for a in -r..=r {
                for b in -r..=r {
                    if a.abs() == r || b.abs() == r {
                        let h = self.variant(x + a, z + b, 5) + 1;
                        for y in 1..=h {
                            if a == 0 && b == r && y <= 2 {
                                continue;
                            }
                            let material = match (self.s.warm, self.variant(a + y, b, 4)) {
                                (true, 0) => Block::CHISELED_SANDSTONE,
                                (true, _) => Block::CUT_SANDSTONE,
                                (false, 0) => Block::MOSSY_STONE_BRICKS,
                                (false, 1) => Block::CRACKED_STONE_BRICKS,
                                _ => Block::STONE_BRICKS,
                            };
                            self.set(x + a, y, z + b, material);
                        }
                    } else if self.variant(a + x, b + z, 6) == 0 {
                        self.set(
                            x + a,
                            0,
                            z + b,
                            if self.s.warm {
                                Block::SUSPICIOUS_SAND
                            } else {
                                Block::SUSPICIOUS_GRAVEL
                            },
                        );
                    }
                }
            }
            self.chest(x + 1, 1, z - 1, 2, "ruins");
            self.mark(x - 1, 1, z, "drowned");
        }
    }
    pub(super) fn monument(&mut self) {
        // Flooded stepped shell, inner galleries, two wings and a raised crown.
        self.platform(0, 0, 29, 29, Block::PRISMARINE);
        self.fill([-28, 1, -28], [28, 17, 28], Block::WATER);
        for y in 1..=13 {
            let r = 29 - y;
            for d in [-r, r] {
                self.fill([d, y, -r], [d, y, r], Block::PRISMARINE_BRICKS);
                self.fill([-r, y, d], [r, y, d], Block::PRISMARINE_BRICKS);
            }
        }
        self.fill([-16, 13, -16], [16, 13, 16], Block::PRISMARINE);
        for sign in [-1, 1] {
            let x = sign * 18;
            self.fill([x - 7, 8, 2], [x + 7, 8, 23], Block::PRISMARINE_BRICKS);
            for a in [-6, 6] {
                self.fill([x + a, 1, 2], [x + a, 7, 22], Block::PRISMARINE);
                for z in [3, 9, 15, 21] {
                    self.set(x + a, 4, z, Block::SEA_LANTERN);
                }
            }
            self.mark(x, 3, 10, "elder_guardian");
            for z in [-20i32, -10, 0, 10, 20] {
                for a in [6, 11, 16, 21] {
                    let u = sign * a;
                    let height = (28 - a.max(z.abs())).min(12);
                    self.fill([u, 1, z], [u, height, z], Block::PRISMARINE_BRICKS);
                    self.set(u, 3, z, Block::SEA_LANTERN);
                }
            }
            for z in [-16, -6, 6, 16] {
                let a = sign * 10;
                self.fill([a - 4, 1, z - 4], [a + 4, 5, z + 4], Block::PRISMARINE);
                self.fill([a - 3, 1, z - 3], [a + 3, 4, z + 3], Block::WATER);
                self.fill([a - 1, 1, z - 4], [a + 1, 3, z + 4], Block::WATER);
                self.fill([a - 4, 1, z - 1], [a + 4, 3, z + 1], Block::WATER);
                self.set(a, 5, z, Block::SEA_LANTERN);
            }
        }
        self.fill([-3, 1, 21], [3, 5, 29], Block::WATER);
        for z in [10, 15, 20, 25] {
            for x in [-4, 4] {
                self.fill([x, 1, z], [x, 6, z], Block::PRISMARINE_BRICKS);
                self.set(x, 5, z, Block::SEA_LANTERN);
            }
            self.fill([-4, 7, z], [4, 7, z], Block::DARK_PRISMARINE);
        }
        self.fill([-6, 13, -6], [6, 18, 6], Block::PRISMARINE_BRICKS);
        self.fill([-5, 13, -5], [5, 17, 5], Block::WATER);
        self.fill([-2, 11, -2], [2, 14, 2], Block::WATER);
        for x in [-5, 5] {
            for z in [-5, 5] {
                self.fill([x, 18, z], [x, 20, z], Block::PRISMARINE_BRICKS);
                self.set(x, 21, z, Block::SEA_LANTERN);
            }
        }
        self.mark(0, 14, 1, "elder_guardian");
        self.fill([-2, 2, -4], [1, 5, -1], Block::DARK_PRISMARINE);
        self.fill([-1, 3, -3], [0, 4, -2], Block::GOLD_BLOCK);
        for x in [-4, 4] {
            self.mark(x, 3, -6, "guardian");
        }
        for x in [-18, 18] {
            self.fill([x - 3, 7, -19], [x + 3, 7, -13], Block::WET_SPONGE);
        }
    }
}
