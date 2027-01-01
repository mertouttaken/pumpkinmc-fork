use super::*;
impl Brush<'_> {
    pub(super) fn outer(&mut self) {
        match self.s.kind {
            "arena" => {
                for i in 0..10 {
                    let a = i as f64 * std::f64::consts::TAU / 10.;
                    let (x, z, h) = (
                        (42. * a.cos()).round() as i32,
                        (42. * a.sin()).round() as i32,
                        11 + 3 * i,
                    );
                    for u in -3..=3 {
                        for v in -3..=3 {
                            if u * u + v * v <= 5 + i / 2 {
                                self.fill([x + u, -26, z + v], [x + u, h, z + v], Block::OBSIDIAN);
                            }
                        }
                    }
                    self.set(x, h + 1, z, Block::BEDROCK);
                    self.mark(x, h + 2, z, "end_crystal");
                }
                self.fill([-4, -4, -4], [4, -1, 4], Block::END_STONE);
                self.clear([-4, 0, -4], [4, 8, 4]);
                for x in -3..=3 {
                    for z in -3..=3 {
                        if x * x + z * z <= 10 {
                            self.set(x, 0, z, Block::BEDROCK);
                        }
                    }
                }
                self.fill([0, 1, 0], [0, 3, 0], Block::BEDROCK);
                self.mark(0, 24, 0, "ender_dragon");
            }
            "end_city" => {
                for (x, z, n) in [(0, 0, 5), (18, 0, 3), (0, 18, 4), (-18, 0, 4)] {
                    self.fill([x - 3, -26, z - 3], [x + 3, 0, z + 3], Block::PURPUR_BLOCK);
                    for i in 0..n {
                        let y = i * 6;
                        self.fill(
                            [x - 4, y, z - 4],
                            [x + 4, y + 6, z + 4],
                            Block::END_STONE_BRICKS,
                        );
                        self.clear([x - 3, y + 1, z - 3], [x + 3, y + 5, z + 3]);
                        self.fill(
                            [x - 5, y + 6, z - 5],
                            [x + 5, y + 6, z + 5],
                            Block::PURPUR_BLOCK,
                        );
                        self.fill(
                            [x - 2, y + 2, z - 4],
                            [x + 2, y + 3, z - 4],
                            Block::MAGENTA_STAINED_GLASS,
                        );
                        self.fill(
                            [x - 3, y + 1, z - 3],
                            [x - 3, y + 6, z - 3],
                            Block::PURPUR_PILLAR,
                        );
                        for t in 1..=6 {
                            self.facing(x - 2, y + t, z - 3, Block::LADDER, 1);
                        }
                        self.mark(x + 2, y + 1, z + 2, "shulker");
                    }
                    self.chest(x + 2, n * 6 - 5, z - 2, 2, "end_city");
                }
                for i in -18i32..=18 {
                    for j in -1..=1 {
                        self.fill([i, 6, j], [i, 6, j], Block::PURPUR_BLOCK);
                        self.clear([i, 7, j], [i, 9, j]);
                        if i > 0 {
                            self.set(j, 6, i, Block::PURPUR_BLOCK);
                            self.clear([j, 7, i], [j, 9, i]);
                        }
                    }
                }
                if self.s.seed % 2 == 0 {
                    self.fill([26, 18, -7], [32, 20, 7], Block::PURPUR_BLOCK);
                    self.clear([27, 19, -6], [31, 20, 6]);
                    self.fill([29, 19, 0], [29, 29, 0], Block::PURPUR_PILLAR);
                    self.fill([26, 27, 0], [32, 27, 0], Block::PURPUR_BLOCK);
                    self.chest(28, 19, 4, 0, "end_city");
                    self.chest(30, 19, 4, 0, "end_city");
                    self.mark(
                        29,
                        20,
                        5,
                        ["elytra_n", "elytra_e", "elytra_s", "elytra_w"][self.s.turn as usize],
                    );
                    self.mark(28, 19, -4, "shulker");
                    self.facing(29, 21, -7, Block::DRAGON_WALL_HEAD, 0);
                }
            }
            "nether_fossil" => {
                for i in -4..=4 {
                    self.set(i, 0, 0, Block::BONE_BLOCK);
                    if i % 2 == 0 {
                        for t in [-1, 1] {
                            self.fill([i, 0, t * 2], [i, 3, t * 2], Block::BONE_BLOCK);
                            self.set(i, 0, t, Block::BONE_BLOCK);
                        }
                    }
                }
            }
            "ruined_portal_nether" => {
                for x in -2i32..=2 {
                    for y in 0..=5 {
                        if (x.abs() == 2 || y == 0 || y == 5) && self.variant(x, y, 5) != 0 {
                            self.set(x, y, 0, Block::OBSIDIAN);
                        }
                    }
                }
                self.chest(3, 1, 1, 1, "ruined_portal");
            }
            "fortress" => {
                for i in -34i32..=34 {
                    for j in -2i32..=2 {
                        for (x, z) in [(i, j), (j, i)] {
                            self.fill(
                                [x, if i % 13 == 0 { -43 } else { -2 }, z],
                                [x, 0, z],
                                Block::NETHER_BRICKS,
                            );
                            self.clear([x, 1, z], [x, 5, z]);
                            if j.abs() == 2 {
                                self.set(x, 1, z, Block::NETHER_BRICK_FENCE);
                            }
                        }
                    }
                }
                for (x, z) in [(24, 0), (-24, 0), (0, 24), (0, -24)] {
                    self.fill([x - 5, -2, z - 5], [x + 5, 0, z + 5], Block::NETHER_BRICKS);
                    for u in [-5, 5] {
                        for v in [-5, 5] {
                            self.fill([x + u, 1, z + v], [x + u, 6, z + v], Block::NETHER_BRICKS);
                        }
                    }
                    self.fill([x - 5, 6, z - 5], [x + 5, 6, z + 5], Block::NETHER_BRICKS);
                    if x != 0 {
                        self.spawner(x, 1, z, "blaze_spawner");
                    } else {
                        self.chest(x + 3, 1, z, 3, "fortress");
                        self.fill([x - 4, 0, z - 3], [x - 3, 0, z + 3], Block::SOUL_SAND);
                        self.fill([x - 4, 1, z - 3], [x - 3, 1, z + 3], Block::NETHER_WART);
                    }
                    self.mark(x + 1, 1, z, "wither_skeleton");
                }
            }
            _ => {
                self.room(0, 0, 12, 15, Block::POLISHED_BLACKSTONE_BRICKS);
                self.clear([-2, 1, 9], [2, 5, 12]);
                for i in [-8, 8] {
                    for j in [-8, 8] {
                        self.fill([i - 2, 1, j - 2], [i + 2, 18, j + 2], Block::BLACKSTONE);
                        self.mark(i, 1, j / 2, "piglin_brute");
                        self.chest(i, 1, j / 2 + 1, 0, "bastion");
                    }
                }
                self.fill([-5, 0, -5], [5, 0, 5], Block::LAVA);
                self.fill([-2, 0, -2], [2, 1, 2], Block::GOLD_BLOCK);
                self.mark(0, 2, 0, "piglin");
            }
        }
    }
}
