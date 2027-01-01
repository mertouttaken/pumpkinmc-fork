//! Dry-land structures. Heights are relative to the local foundation.
use super::*;
impl Brush<'_> {
    pub(super) fn pyramid(&mut self) {
        self.platform(0, 0, 10, 10, Block::SANDSTONE);
        for level in 1..=9 {
            let r = 10 - level;
            self.fill([-r, level, -r], [r, level, r], Block::SANDSTONE);
        }
        self.clear([-5, 1, -5], [5, 5, 5]);
        self.clear([-2, 6, -2], [2, 7, 2]);
        self.clear([-1, 1, 5], [1, 3, 10]);
        for sign in [-1, 1] {
            let x = sign * 8;
            self.fill([x - 2, 1, 6], [x + 2, 8, 10], Block::CUT_SANDSTONE);
            self.fill([x - 1, 9, 7], [x + 1, 9, 9], Block::SMOOTH_SANDSTONE);
            self.clear([x - 1, 1, 7], [x + 1, 6, 9]);
            self.clear([x.min(0), 1, 7], [x.max(0), 3, 8]);
            for n in 1..8 {
                self.set(
                    x,
                    n,
                    10,
                    if n == 5 {
                        Block::CHISELED_SANDSTONE
                    } else {
                        Block::ORANGE_TERRACOTTA
                    },
                );
                if matches!(n, 3 | 5 | 7) {
                    for k in [-1, 1] {
                        self.set(x + k, n, 10, Block::ORANGE_TERRACOTTA);
                    }
                }
            }
            for side in [-1, 1] {
                self.fill(
                    [3 * sign, 1, 3 * side],
                    [3 * sign, 5, 3 * side],
                    Block::CUT_SANDSTONE,
                );
                self.fill(
                    [sign * 4, 0, side * 2],
                    [sign * 4, 0, side * 2],
                    Block::ORANGE_TERRACOTTA,
                );
            }
        }
        // Concealed shaft and four individually accessible treasure alcoves.
        self.fill([-4, -14, -4], [4, -1, 4], Block::SANDSTONE);
        self.clear([-3, -11, -3], [3, -9, 3]);
        self.clear([-1, -8, -1], [1, -1, 1]);
        self.fill([-1, -13, -1], [1, -13, 1], Block::TNT);
        self.set(0, -11, 0, Block::STONE_PRESSURE_PLATE);
        for (x, z, dir) in [(0, -3, 2), (3, 0, 3), (0, 3, 0), (-3, 0, 1)] {
            self.chest(x, -11, z, dir, "pyramid");
        }
        for a in -3i32..=3 {
            for b in -3i32..=3 {
                if a.abs() + b.abs() == 2 || a == 0 || b == 0 {
                    self.set(a, 0, b, Block::ORANGE_TERRACOTTA);
                }
            }
        }
        self.set(0, 0, 0, Block::BLUE_TERRACOTTA);
        self.fill([5, 0, -8], [8, 0, -5], Block::SAND);
        for (x, z) in [(6, -7), (7, -5), (5, -6)] {
            self.set(x, 0, z, Block::SUSPICIOUS_SAND);
        }
    }
    pub(super) fn igloo(&mut self) {
        self.platform(0, 0, 4, 4, Block::SNOW_BLOCK);
        for y in 1..=5 {
            for x in -4..=4 {
                for z in -4..=4 {
                    let r = x * x + z * z + (y - 1) * (y - 1);
                    if (10..=19).contains(&r) {
                        self.set(x, y, z, Block::SNOW_BLOCK);
                    }
                }
            }
        }
        self.fill([-1, 0, 3], [1, 3, 6], Block::SNOW_BLOCK);
        self.clear([0, 1, 3], [0, 2, 6]);
        for x in [-4, 4] {
            self.set(x, 2, 0, Block::ICE);
        }
        self.facing(2, 1, -1, Block::FURNACE, 3);
        self.set(2, 1, 0, Block::CRAFTING_TABLE);
        for (z, part) in [(-1, "head"), (0, "foot")] {
            let bed = Block::RED_BED;
            let face = ["north", "east", "south", "west"][self.s.turn as usize];
            self.id(
                -2,
                1,
                z,
                bed.with_property_values(bed.default_state_id, &[("part", part), ("facing", face)])
                    .unwrap_or(bed.default_state_id),
            );
        }
        self.fill([-1, 1, -1], [1, 1, 2], Block::WHITE_CARPET);
        if self.s.seed & 1 != 0 {
            return;
        }
        let y = -18 - self.variant(17, 31, 9);
        self.stone_wall([-4, y - 1, -5], [4, y + 4, 3]);
        self.clear([-3, y, -4], [3, y + 3, 2]);
        self.stone_wall([-1, y + 4, 0], [1, -1, 2]);
        for h in y..0 {
            self.facing(0, h, 1, Block::LADDER, 2);
        }
        self.facing(0, 0, 1, Block::SPRUCE_TRAPDOOR, 2);
        self.fill([-3, y, -2], [3, y + 2, -2], Block::IRON_BARS);
        self.fill([0, y, -4], [0, y + 2, -3], Block::STONE_BRICKS);
        self.mark(-2, y, -3, "villager");
        self.mark(2, y, -3, "zombie_villager");
        self.set(-3, y, 0, Block::BREWING_STAND);
        self.set(3, y, 1, Block::CAULDRON);
        self.chest(3, y, 0, 3, "igloo");
        self.set(1, y, 2, Block::TORCH);
    }
    pub(super) fn hut(&mut self) {
        // Open stilts instead of a solid dirt pedestal.
        for x in [-3, 3] {
            for z in [-3, 3] {
                if let Some((a, b)) = self.local(x, z) {
                    let mut floor = 0;
                    while floor > -20
                        && !get_state_by_state_id(state(self.b, a, self.s.y + floor, b))
                            .is_some_and(|s| s.is_solid)
                    {
                        floor -= 1;
                    }
                    self.fill([x, floor, z], [x, 5, z], Block::OAK_LOG);
                }
            }
        }
        self.fill([-3, 2, -3], [3, 2, 5], Block::SPRUCE_PLANKS);
        self.fill([-2, 3, -3], [2, 5, 3], Block::SPRUCE_PLANKS);
        for x in [-3, 3] {
            self.fill([x, 3, -2], [x, 5, 2], Block::SPRUCE_PLANKS);
            self.clear([x, 4, -1], [x, 4, 1]);
            self.set(x, 4, 0, Block::OAK_FENCE);
            self.fill([x, 3, 4], [x, 3, 5], Block::OAK_FENCE);
        }
        self.clear([-2, 3, -2], [2, 5, 2]);
        self.clear([0, 3, 3], [0, 4, 3]);
        self.fill([-4, 6, -4], [4, 6, 4], Block::SPRUCE_PLANKS);
        for t in -4..=4 {
            self.facing(t, 6, -4, Block::SPRUCE_STAIRS, 2);
            self.facing(t, 6, 4, Block::SPRUCE_STAIRS, 0);
        }
        self.set(2, 3, 1, Block::CAULDRON);
        self.set(-2, 3, -2, Block::CRAFTING_TABLE);
        self.set(-2, 4, -2, Block::POTTED_RED_MUSHROOM);
        self.mark(0, 3, -1, "witch");
        self.mark(1, 3, 1, "cat");
    }
    pub(super) fn portal(&mut self) {
        let giant = self.variant(0, 0, 8) == 0;
        let (r, h) = if giant { (4, 9) } else { (2, 5) };
        for x in -9i32..=9 {
            for z in -8i32..=8 {
                if x * x + z * z > 29 + self.variant(x, z, 36) {
                    continue;
                }
                let v = if self.variant(z, x, 7) == 0 {
                    Block::MAGMA_BLOCK
                } else {
                    Block::NETHERRACK
                };
                self.platform(x, z, 0, 0, v);
            }
        }
        self.fill([-r - 1, 0, -1], [r + 1, 0, 1], Block::STONE_BRICKS);
        for x in -r..=r {
            for y in 0..=h {
                if x.abs() != r && y != 0 && y != h {
                    continue;
                }
                if x == r && y > h / 2 || y == h && x > 0 || self.variant(x, y, 11) == 0 {
                    continue;
                }
                self.set(
                    x,
                    y,
                    0,
                    if self.variant(y, x, 6) == 0 {
                        Block::CRYING_OBSIDIAN
                    } else {
                        Block::OBSIDIAN
                    },
                );
            }
        }
        for sign in [-1, 1] {
            self.stone_wall([sign * (r + 1), 1, 0], [sign * (r + 1), 2, 0]);
            self.facing(sign * (r + 1), 1, 1, Block::STONE_BRICK_STAIRS, 0);
        }
        self.set(-r, h + 1, 0, Block::GOLD_BLOCK);
        match self.s.variant {
            "ruined_portal_ocean" => self.set(1, 0, -3, Block::MAGMA_BLOCK),
            "ruined_portal_desert" => self.fill([-3, 0, 3], [3, 0, 4], Block::SANDSTONE),
            "ruined_portal_jungle" | "ruined_portal_swamp" => {
                self.fill([-3, 0, 3], [3, 0, 4], Block::MOSSY_COBBLESTONE);
                self.set(0, 1, 4, Block::JUNGLE_LEAVES);
            }
            "ruined_portal_mountain" => self.fill([-3, 0, 3], [3, 0, 4], Block::STONE_BRICKS),
            _ => self.set(1, 0, -3, Block::LAVA),
        }
        self.chest(r + 1, 1, 2, 2, "ruined_portal");
    }
    pub(super) fn outpost(&mut self) {
        self.platform(0, 0, 6, 6, Block::COBBLESTONE);
        for y in [1, 6, 11, 16] {
            self.fill([-4, y, -4], [4, y, 4], Block::DARK_OAK_PLANKS);
            for x in [-4, 4] {
                for z in [-4, 4] {
                    self.fill([x, y, z], [x, y + 4, z], Block::DARK_OAK_LOG);
                }
            }
        }
        for d in [-4, 4] {
            self.fill([d, 1, -3], [d, 5, 3], Block::COBBLESTONE);
            self.fill([-3, 1, d], [3, 5, d], Block::MOSSY_COBBLESTONE);
            for h in [6, 11] {
                self.fill([d, h + 1, -3], [d, h + 2, 3], Block::DARK_OAK_PLANKS);
                self.fill([-3, h + 1, d], [3, h + 2, d], Block::DARK_OAK_PLANKS);
            }
        }
        self.clear([0, 1, 4], [0, 3, 4]);
        self.facing(0, 1, 5, Block::COBBLESTONE_STAIRS, 0);
        self.fill([-6, 16, -6], [6, 16, 6], Block::DARK_OAK_PLANKS);
        for d in [-6, 6] {
            self.fill([d, 17, -6], [d, 17, 6], Block::DARK_OAK_FENCE);
            self.fill([-6, 17, d], [6, 17, d], Block::DARK_OAK_FENCE);
        }
        self.fill([-6, 21, -6], [6, 21, 6], Block::DARK_OAK_PLANKS);
        self.fill([-4, 22, -4], [4, 22, 4], Block::DARK_OAK_PLANKS);
        self.fill([-2, 23, -2], [2, 23, 2], Block::DARK_OAK_PLANKS);
        self.fill([0, 1, -4], [0, 16, -4], Block::DARK_OAK_LOG);
        for y in 2..=16 {
            self.facing(0, y, -3, Block::LADDER, 2);
        }
        self.chest(3, 17, 2, 3, "outpost");
        for (x, y, z) in [(0, 17, 0), (-3, 17, 2), (2, 7, 1)] {
            self.mark(x, y, z, "pillager");
        }
        self.platform(13, 5, 3, 3, Block::OAK_PLANKS);
        for d in [-2, 2] {
            self.fill([13 + d, 1, 3], [13 + d, 3, 7], Block::DARK_OAK_FENCE);
            self.fill([11, 1, 5 + d], [15, 3, 5 + d], Block::DARK_OAK_FENCE);
        }
        self.fill([11, 4, 3], [15, 4, 7], Block::DARK_OAK_PLANKS);
        if self.s.seed & 1 == 0 {
            self.mark(13, 1, 5, "iron_golem");
        } else {
            self.mark(13, 2, 5, "allay");
        }
        self.platform(-14, -6, 4, 4, Block::DIRT_PATH);
        for a in -3i32..=3 {
            self.fill(
                [-14 + a, 4 - a.abs(), -9],
                [-14 + a, 4 - a.abs(), -3],
                Block::WHITE_WOOL,
            );
        }
        for z in [-9, -3] {
            self.fill([-14, 1, z], [-14, 3, z], Block::DARK_OAK_FENCE);
        }
        for x in [-3, 0, 3] {
            self.platform(x, 14, 0, 0, Block::DIRT);
            self.set(x, 1, 14, Block::HAY_BLOCK);
            self.set(x, 2, 14, Block::CARVED_PUMPKIN);
        }
    }
}
