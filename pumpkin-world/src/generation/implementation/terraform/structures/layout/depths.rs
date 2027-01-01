use super::*;
impl Brush<'_> {
    pub(super) fn dungeon(&mut self) {
        let a = 3 + self.variant(0, 1, 2);
        let b = 3 + self.variant(0, 2, 2);
        self.fill([-a, 0, -b], [a, 4, b], Block::COBBLESTONE);
        self.clear([1 - a, 1, 1 - b], [a - 1, 3, b - 1]);
        for x in -a..=a {
            for z in -b..=b {
                if self.variant(x, z, 4) != 0 {
                    self.set(x, 0, z, Block::MOSSY_COBBLESTONE);
                }
            }
        }
        self.clear([0, 1, b], [1, 2, b + 2]);
        self.spawner(0, 1, 0, "spawner");
        self.chest(1 - a, 1, 0, 1, "dungeon");
        if self.s.seed % 4 != 0 {
            self.chest(a - 1, 1, -1, 3, "dungeon");
        }
    }
    // Run timber galleries along either axis. Only bridge air beneath tracks.
    fn gallery(&mut self, axis: bool, offset: i32, start: i32, end: i32, rail: bool) {
        let coord = |a: i32, t: i32| {
            if axis {
                (t, offset + a)
            } else {
                (offset + a, t)
            }
        };
        for t in start..=end {
            let frame = t.rem_euclid(5) == 0;
            for a in -1i32..=1 {
                let (x, z) = coord(a, t);
                if self.local(x, z).is_none() {
                    continue;
                }
                self.clear([x, 1, z], [x, 3, z]);
                self.set(
                    x,
                    0,
                    z,
                    if self.s.variant == "mineshaft_mesa" {
                        Block::DARK_OAK_PLANKS
                    } else {
                        Block::OAK_PLANKS
                    },
                );
                if frame {
                    if a != 0 {
                        self.fill(
                            [x, 1, z],
                            [x, 2, z],
                            if self.s.variant == "mineshaft_mesa" {
                                Block::DARK_OAK_FENCE
                            } else {
                                Block::OAK_FENCE
                            },
                        );
                    }
                    self.set(
                        x,
                        3,
                        z,
                        if self.s.variant == "mineshaft_mesa" {
                            Block::DARK_OAK_PLANKS
                        } else {
                            Block::OAK_PLANKS
                        },
                    );
                } else if a != 0 && self.variant(x, z, 7) == 0 {
                    self.set(x, 3, z, Block::COBWEB);
                }
                if rail && a == 0 && self.variant(x, z, 8) != 0 {
                    self.track(x, z, axis);
                }
            }
        }
    }
    fn track(&mut self, x: i32, z: i32, axis: bool) {
        let rail = Block::RAIL;
        let shape = if axis ^ (self.s.turn % 2 == 1) {
            "east_west"
        } else {
            "north_south"
        };
        self.id(
            x,
            1,
            z,
            rail.with_property_values(rail.default_state_id, &[("shape", shape)])
                .unwrap_or(rail.default_state_id),
        );
    }
    pub(super) fn mine(&mut self) {
        self.gallery(false, 0, -31, 31, true);
        for d in [-1, 1] {
            self.gallery(true, d * 12, -27, 28, false);
            self.gallery(false, d * 20, -24, 25, true);
            self.gallery(true, d * 22, -20, 20, false);
            self.track(d * 20, 6 * d, false);
            self.mark(d * 20, 1, 6 * d, "minecart");
        }
        self.fill([-4, 0, -4], [4, 0, 4], Block::DIRT);
        self.clear([-4, 1, -4], [4, 4, 4]);
        self.fill([6, 1, 11], [13, 3, 13], Block::COBWEB);
        self.spawner(10, 1, 12, "cave_spider_spawner");
        for d in [-12, 12] {
            for x in [-20, 0, 20] {
                self.clear([x - 1, 1, d - 1], [x + 1, 3, d + 1]);
                self.track(x, d, false);
            }
        }
    }
    fn hall(&mut self, axis: bool, offset: i32, a: i32, b: i32, wall: Block) {
        let at = |t: i32, u: i32, h: i32| {
            if axis {
                [t, h, offset + u]
            } else {
                [offset + u, h, t]
            }
        };
        self.fill(at(a, -2, 0), at(b, 2, 4), wall);
        self.clear(at(a, -1, 1), at(b, 1, 3));
    }
    pub(super) fn fortress(&mut self) {
        for d in [-18, 18] {
            self.hall(true, d, -20, 20, Block::STONE_BRICKS);
            self.hall(false, d, -18, 18, Block::STONE_BRICKS);
        }
        self.hall(true, 0, -21, 21, Block::STONE_BRICKS);
        self.hall(false, 0, -18, 18, Block::STONE_BRICKS);
        for x in [-18, 0, 18] {
            for z in [-18, 0, 18] {
                let r = if x == 0 && z == 0 { 7 } else { 5 };
                let height = if x == -18 && z == 0 { 10 } else { 6 };
                self.stone_wall([x - r, 0, z - r], [x + r, height, z + r]);
                self.clear(
                    [x - r + 1, 1, z - r + 1],
                    [x + r - 1, height - 1, z + r - 1],
                );
                for d in [-1, 1] {
                    if x * d < 18 {
                        self.clear([x + r * d, 1, z - 1], [x + r * d, 3, z + 1]);
                    }
                    if z * d < 18 {
                        self.clear([x - 1, 1, z + r * d], [x + 1, 3, z + r * d]);
                    }
                }
                self.set(x + 2, 1, z - 2, Block::TORCH);
                if x == -18 && z == 0 {
                    for a in [-4, -2, 2, 4] {
                        for side in [-1, 1] {
                            self.fill([x + a, 1, side * 3], [x + a, 4, side * 3], Block::BOOKSHELF);
                        }
                    }
                    self.fill(
                        [x - 4, 5, -4],
                        [x + 4, 5, 4],
                        if self.s.variant == "mineshaft_mesa" {
                            Block::DARK_OAK_PLANKS
                        } else {
                            Block::OAK_PLANKS
                        },
                    );
                    self.clear([x - 2, 5, -2], [x + 2, 5, 2]);
                    for d in [-4, 4] {
                        self.fill([x - 4, 6, d], [x + 4, 8, d], Block::BOOKSHELF);
                    }
                    for y in 1..=5 {
                        self.facing(x - 4, y, 1, Block::LADDER, 1);
                    }
                    self.chest(x - 3, 1, 2, 1, "library_stronghold");
                    self.chest(x + 3, 6, 2, 3, "library_stronghold");
                } else if x != 0 && z != 0 {
                    self.chest(x + 3, 1, z + 3, 0, "stronghold");
                    self.fill([x - 2, 1, z - 4], [x - 2, 4, z - 2], Block::IRON_BARS);
                } else if z != 0 {
                    self.fill([x - 2, 1, z - 2], [x + 2, 1, z + 2], Block::STONE_BRICKS);
                    self.fill([x - 1, 1, z - 1], [x + 1, 1, z + 1], Block::WATER);
                } else if x == 18 {
                    for i in 0..5 {
                        self.fill(
                            [x - 2 + i, 1, z - 2],
                            [x - 2 + i, 1 + i, z - 1],
                            Block::STONE_BRICKS,
                        );
                    }
                }
            }
        }
        self.fill([-1, 0, -1], [1, 0, 1], Block::LAVA);
        for a in -1..=1 {
            for (x, z, dir) in [(a, -2, 2), (a, 2, 0), (2, a, 3), (-2, a, 1)] {
                let frame = Block::END_PORTAL_FRAME;
                let face = ["north", "east", "south", "west"][((self.s.turn + dir) % 4) as usize];
                let eye = if self.variant(x, z, 10) == 0 {
                    "true"
                } else {
                    "false"
                };
                self.id(
                    x,
                    1,
                    z,
                    frame
                        .with_property_values(
                            frame.default_state_id,
                            &[("facing", face), ("eye", eye)],
                        )
                        .unwrap_or(frame.default_state_id),
                );
            }
            self.facing(a, 1, 3, Block::STONE_BRICK_STAIRS, 0);
        }
        for x in [-5, 5] {
            self.fill([x, 0, -4], [x, 0, -1], Block::LAVA);
        }
        self.spawner(0, 1, 5, "silverfish_spawner");
    }
    pub(super) fn trials(&mut self) {
        self.hall(true, 0, -26, 26, Block::TUFF_BRICKS);
        for x in [-22, 0, 22] {
            self.hall(false, x, -20, 20, Block::TUFF_BRICKS);
        }
        for x in [-22, 0, 22] {
            for z in [-20, 0, 20] {
                let r = if z == 0 { 8 } else { 6 };
                self.room(x, z, r, 9, Block::TUFF_BRICKS);
                self.fill(
                    [x - r + 1, 0, z - r + 1],
                    [x + r - 1, 0, z + r - 1],
                    Block::POLISHED_TUFF,
                );
                for d in [-1, 1] {
                    if z * d < 20 {
                        self.clear([x - 1, 1, z + d * r], [x + 1, 3, z + d * r]);
                    }
                    if z == 0 && x * d < 22 {
                        self.clear([x + d * r, 1, z - 1], [x + d * r, 3, z + 1]);
                    }
                    for e in [-1, 1] {
                        let a = x + d * (r - 2);
                        let b = z + e * (r - 2);
                        self.fill([a, 1, b], [a, 8, b], Block::CHISELED_COPPER);
                        for y in [3, 7] {
                            let bulb = Block::COPPER_BULB;
                            self.id(
                                a,
                                y,
                                b,
                                bulb.with_property_values(
                                    bulb.default_state_id,
                                    &[("lit", "true")],
                                )
                                .unwrap_or(bulb.default_state_id),
                            );
                        }
                        self.fill(
                            [x + d * (r - 1), 4, z - r + 1],
                            [x + d * (r - 1), 4, z + r - 1],
                            Block::COPPER_GRATE,
                        );
                    }
                }
                if z == 0 {
                    self.set(x, 1, z, Block::TRIAL_SPAWNER);
                    self.mark(x, 1, z, "trial");
                    self.fill(
                        [x - 1, 0, z - 1],
                        [x + 1, 0, z + 1],
                        Block::OXIDIZED_CUT_COPPER,
                    );
                } else {
                    self.chest(x - 3, 1, z + 2, 1, "trial_supply");
                    if z > 0 {
                        self.facing(x + 3, 1, z + 2, Block::VAULT, 3);
                        self.mark(x + 3, 1, z + 2, "vault");
                        let b = Block::VAULT;
                        self.id(
                            x + 3,
                            2,
                            z - 2,
                            b.with_property_values(b.default_state_id, &[("ominous", "true")])
                                .unwrap_or(b.default_state_id),
                        );
                        self.mark(x + 3, 2, z - 2, "ominous_vault");
                    }
                    for a in -2i32..=2 {
                        self.fill(
                            [x + a, 1, z - 2],
                            [x + a, 3 - a.abs(), z - 2],
                            Block::CUT_COPPER,
                        );
                    }
                    self.set(x + 2, 1, z + 2, Block::DECORATED_POT);
                }
            }
        }
    }
    pub(super) fn city(&mut self) {
        // Large continuous vault. Retain a solid shell against exterior aquifers.
        for x in -38i32..=38 {
            for z in -38i32..=38 {
                if x * x + z * z > 1450 || self.local(x, z).is_none() {
                    continue;
                }
                let ceiling = 15 + (1450 - x * x - z * z) / 180;
                self.set(x, ceiling, z, Block::DEEPSLATE);
                self.clear([x, 1, z], [x, ceiling - 1, z]);
                self.set(
                    x,
                    0,
                    z,
                    if self.variant(x, z, 5) == 0 {
                        Block::DEEPSLATE_TILES
                    } else {
                        Block::SCULK
                    },
                );
                if x.abs() <= 2 || z.abs() <= 2 {
                    self.set(x, 0, z, Block::GRAY_WOOL);
                }
            }
        }
        for d in [-1, 1] {
            self.fill(
                [d * 10, 1, -2],
                [d * 10, 12, -2],
                Block::REINFORCED_DEEPSLATE,
            );
            self.fill([d * 11, 1, -3], [d * 11, 10, -1], Block::DEEPSLATE_BRICKS);
            for e in [-1, 1] {
                let x = d * 19;
                let z = e * 19;
                self.fill([x - 5, 0, z - 5], [x + 5, 0, z + 5], Block::DEEPSLATE_TILES);
                for a in [-4, 4] {
                    for b in [-4, 4] {
                        let h = 3 + self.variant(x + a, z + b, 7);
                        self.fill(
                            [x + a, 1, z + b],
                            [x + a, h, z + b],
                            Block::DEEPSLATE_BRICKS,
                        );
                        self.set(x + a, h + 1, z + b, Block::SOUL_LANTERN);
                    }
                }
                self.fill(
                    [x - 5, 1, z - 5],
                    [x + 5, 2, z - 5],
                    Block::CRACKED_DEEPSLATE_BRICKS,
                );
                self.chest(x + 2, 1, z + 2, 3, "ancient_city");
                self.set(x - 2, 1, z, Block::SCULK_SENSOR);
                let shrieker = Block::SCULK_SHRIEKER;
                self.id(
                    x,
                    1,
                    z,
                    shrieker
                        .with_property_values(shrieker.default_state_id, &[("can_summon", "true")])
                        .unwrap_or(shrieker.default_state_id),
                );
                self.set(x + 3, 1, z - 3, Block::SCULK_CATALYST);
            }
            for a in [-30, -20, -10, 0, 10, 20, 30] {
                self.fill([d * 4, 1, a], [d * 4, 4, a], Block::DEEPSLATE_BRICKS);
                self.set(d * 4, 5, a, Block::SOUL_LANTERN);
            }
        }
        self.fill([-10, 1, -2], [10, 1, -2], Block::REINFORCED_DEEPSLATE);
        self.fill([-10, 13, -2], [10, 13, -2], Block::REINFORCED_DEEPSLATE);
        self.fill([-8, -6, -6], [8, -1, 6], Block::DEEPSLATE_BRICKS);
        self.clear([-7, -5, -5], [7, -2, 5]);
        self.set(0, -5, 0, Block::REDSTONE_BLOCK);
        self.set(1, -5, 0, Block::REDSTONE_LAMP);
        for i in 0..6 {
            self.clear([0, -5 + i, 5 + i], [0, 1, 5 + i]);
            self.facing(0, -5 + i, 5 + i, Block::DEEPSLATE_BRICK_STAIRS, 0);
        }
    }
    pub(super) fn catacombs(&mut self) {
        self.hall(true, 0, -16, 16, Block::MOSSY_STONE_BRICKS);
        for x in [-16, 0, 16] {
            self.room(x, 0, 5, 6, Block::MOSSY_STONE_BRICKS);
            self.clear([x - 5, 1, 0], [x + 5, 2, 0]);
            self.fill([x - 3, 1, -3], [x + 3, 1, -3], Block::BONE_BLOCK);
            self.spawner(x, 1, 2, "spawner");
            self.chest(x + 3, 1, 2, 3, "catacombs");
        }
    }
}
