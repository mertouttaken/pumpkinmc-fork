use super::*;

use super::jigsaw::pieces;
impl Brush<'_> {
    pub(super) fn mansion(&mut self) {
        let rooms = pieces(self.s.seed);
        for &(a, b, _, _) in &rooms {
            let (x, z) = (9 * a, 9 * b);
            self.platform(x, z, 4, 4, Block::COBBLESTONE);
            self.clear([x - 4, 1, z - 4], [x + 4, 19, z + 4]);
            for floor in 0..3 {
                let y = floor * 6;
                self.fill(
                    [x - 4, y, z - 4],
                    [x + 4, y + 5, z + 4],
                    Block::DARK_OAK_PLANKS,
                );
                self.clear([x - 3, y + 1, z - 3], [x + 3, y + 5, z + 3]);
                self.fill([x - 3, y, z - 3], [x + 3, y, z + 3], Block::BIRCH_PLANKS);
                for t in [-3, 3] {
                    self.facing(
                        x + t,
                        y + 3,
                        z,
                        Block::WALL_TORCH,
                        if t < 0 { 1 } else { 3 },
                    );
                }
                for s in [-1, 1] {
                    for t in [-1, 1] {
                        self.fill(
                            [x + 4 * s, y, z + 4 * t],
                            [x + 4 * s, y + 5, z + 4 * t],
                            Block::DARK_OAK_LOG,
                        );
                    }
                    if !rooms.iter().any(|r| r.0 == a + s && r.1 == b) {
                        self.fill(
                            [x + s * 4, y + 2, z - 1],
                            [x + s * 4, y + 4, z + 1],
                            Block::GLASS,
                        );
                    }
                    if !rooms.iter().any(|r| r.0 == a && r.1 == b + s) {
                        self.fill(
                            [x - 1, y + 2, z + s * 4],
                            [x + 1, y + 4, z + s * 4],
                            Block::GLASS,
                        );
                    }
                }
                if a == 0 && b == 0 {
                    continue;
                }
                match self.variant(x + y, z, 6) {
                    0 => {
                        self.fill(
                            [x - 3, y + 1, z - 3],
                            [x - 2, y + 4, z - 2],
                            Block::BOOKSHELF,
                        );
                        self.set(x + 2, y + 1, z + 2, Block::LECTERN);
                    }
                    1 => {
                        self.chest(x - 2, y + 1, z - 2, 2, "mansion");
                        self.fill([x + 2, y + 1, z + 2], [x + 3, y + 2, z + 3], Block::MELON);
                    }
                    2 => {
                        self.fill(
                            [x - 3, y + 1, z - 3],
                            [x + 3, y + 1, z + 3],
                            Block::RED_CARPET,
                        );
                        self.mark(x, y + 2, z, if floor > 0 { "evoker" } else { "vindicator" });
                    }
                    3 => {
                        self.fill(
                            [x - 3, y + 1, z - 3],
                            [x - 2, y + 3, z + 3],
                            Block::IRON_BARS,
                        );
                        self.mark(x, y + 1, z, "vindicator");
                    }
                    4 => {
                        self.fill(
                            [x - 1, y + 1, z - 1],
                            [x + 1, y + 1, z + 1],
                            Block::OAK_SLAB,
                        );
                        self.set(x, y + 2, z, Block::FLOWER_POT);
                    }
                    _ => {
                        self.fill(
                            [x + 1, y + 1, z + 1],
                            [x + 3, y + 2, z + 3],
                            Block::WHITE_WOOL,
                        );
                        self.chest(x - 2, y + 1, z - 2, 2, "mansion");
                    }
                }
            }
            self.fill(
                [x - 4, 18, z - 4],
                [x + 4, 18, z + 4],
                Block::DARK_OAK_PLANKS,
            );
            for i in 1..=3 {
                self.fill(
                    [x - 4 + i, 18 + i, z - 4 + i],
                    [x + 4 - i, 18 + i, z + 4 - i],
                    Block::DARK_OAK_PLANKS,
                );
            }
        }
        for &(a, b, dx, dz) in rooms.iter().skip(1) {
            for y in [1, 7, 13] {
                for t in [4, 5] {
                    let (x, z) = (9 * a - t * dx, 9 * b - t * dz);
                    self.clear(
                        [x - dz.abs(), y, z - dx.abs()],
                        [x + dz.abs(), y + 3, z + dx.abs()],
                    );
                }
            }
        }
        for y in [0, 6] {
            for t in 0..6 {
                self.fill(
                    [-3, y + 1, t - 3],
                    [-2, y + t + 1, t - 3],
                    Block::DARK_OAK_PLANKS,
                );
                self.clear([-3, y + t + 2, t - 3], [-2, y + t + 4, t - 3]);
            }
        }
        let z = rooms
            .iter()
            .filter(|r| r.0 == 0)
            .map(|r| r.1)
            .max()
            .unwrap()
            * 9;
        self.clear([-1, 1, z + 4], [1, 4, z + 4]);
        self.fill([-1, 0, z + 5], [1, 0, z + 6], Block::COBBLESTONE);
    }
    pub(super) fn trail(&mut self) {
        for i in -12..=12 {
            for j in -1..=1 {
                self.set(i, 0, j, Block::STONE_BRICKS);
                self.set(
                    i,
                    1,
                    j,
                    if self.variant(i, j, 5) == 0 {
                        Block::SUSPICIOUS_GRAVEL
                    } else {
                        Block::GRAVEL
                    },
                );
            }
        }
        for &(a, b, _, _) in &pieces(self.s.seed) {
            if a.abs() > 1 || b.abs() != 1 {
                continue;
            }
            let (x, z) = (a * 7, b * 5);
            for u in -2i32..=2 {
                for v in -2i32..=2 {
                    self.set(x + u, 0, z + v, Block::BRICKS);
                    if u.abs() == 2 || v.abs() == 2 {
                        let n =
                            self.variant(x + u, z + v, 4) + if a == 0 && b == 1 { 5 } else { 1 };
                        self.fill(
                            [x + u, 1, z + v],
                            [x + u, n, z + v],
                            if u == v {
                                Block::YELLOW_TERRACOTTA
                            } else {
                                Block::TERRACOTTA
                            },
                        );
                    } else if self.variant(x + u, z + v, 3) == 0 {
                        self.set(x + u, 1, z + v, Block::SUSPICIOUS_GRAVEL);
                    }
                }
            }
            self.set(x, 1, z, Block::LOOM);
        }
    }
    pub(super) fn temple(&mut self) {
        self.platform(0, 0, 6, 7, Block::COBBLESTONE);
        for (y, r) in [(-5, 6), (0, 6), (5, 4)] {
            self.fill([-r, y, -r - 1], [r, y + 5, r + 1], Block::COBBLESTONE);
            self.clear([1 - r, y + 1, -r], [r - 1, y + 4, r]);
            for x in -r..=r {
                for z in [-r - 1, r + 1] {
                    if self.variant(x + y, z, 3) != 0 {
                        self.fill([x, y + 1, z], [x, y + 4, z], Block::MOSSY_COBBLESTONE);
                    }
                }
            }
        }
        self.clear([-1, 1, 6], [1, 3, 7]);
        for y in [-5, 0] {
            for i in 0..5 {
                let x = if y < 0 { -3 } else { 2 };
                self.fill(
                    [x, y + 1, i - 2],
                    [x + 1, y + i + 1, i - 2],
                    Block::COBBLESTONE,
                );
                self.clear([x, y + i + 2, i - 2], [x + 1, y + i + 4, i - 2]);
            }
        }
        self.chest(3, -4, -5, 2, "jungle_pyramid");
        self.chest(-4, -4, 5, 1, "jungle_pyramid");
        self.fill([-5, -4, 4], [-2, -2, 4], Block::MOSSY_COBBLESTONE);
        for i in -1..=1 {
            self.facing(i, -3, 6, Block::LEVER, 0);
        }
        for x in [1, 4] {
            self.facing(x, -4, -6, Block::DISPENSER, 2);
            self.mark(x, -4, -6, "temple_arrows");
            self.set(x, -4, -5, Block::STONE_PRESSURE_PLATE);
        }
    }
}
