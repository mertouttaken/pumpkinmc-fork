//! Seeded street lots. All choices are made before clipping to the requested chunk.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::generation::implementation::terraform::structures) enum Style {
    Plains,
    Desert,
    Taiga,
    Snow,
    Savanna,
}
impl Style {
    pub(in crate::generation::implementation::terraform::structures) fn at(name: &str) -> Self {
        if name.contains("desert") || name.contains("badlands") {
            Self::Desert
        } else if name.contains("snow") || name.contains("frozen") || name.contains("ice_spikes") {
            Self::Snow
        } else if name.contains("taiga") {
            Self::Taiga
        } else if name.contains("savanna") {
            Self::Savanna
        } else {
            Self::Plains
        }
    }
    fn materials(self) -> Kit {
        use Style::*;
        let (beam, wall, roof, stairs, door) = match self {
            Plains => (
                Block::OAK_LOG,
                Block::OAK_PLANKS,
                Block::OAK_PLANKS,
                Block::OAK_STAIRS,
                Block::OAK_DOOR,
            ),
            Taiga => (
                Block::SPRUCE_LOG,
                Block::SPRUCE_PLANKS,
                Block::SPRUCE_PLANKS,
                Block::SPRUCE_STAIRS,
                Block::SPRUCE_DOOR,
            ),
            Snow => (
                Block::STRIPPED_SPRUCE_LOG,
                Block::WHITE_TERRACOTTA,
                Block::SPRUCE_PLANKS,
                Block::SPRUCE_STAIRS,
                Block::SPRUCE_DOOR,
            ),
            Savanna => (
                Block::ACACIA_LOG,
                Block::ORANGE_TERRACOTTA,
                Block::ACACIA_PLANKS,
                Block::ACACIA_STAIRS,
                Block::ACACIA_DOOR,
            ),
            Desert => (
                Block::CUT_SANDSTONE,
                Block::SMOOTH_SANDSTONE,
                Block::SANDSTONE,
                Block::SANDSTONE_STAIRS,
                Block::JUNGLE_DOOR,
            ),
        };
        Kit {
            beam,
            wall,
            roof,
            stairs,
            door,
        }
    }
}
struct Kit {
    beam: Block,
    wall: Block,
    roof: Block,
    stairs: Block,
    door: Block,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lot {
    Forge,
    Armory,
    Tools,
    Church,
    Library,
    Butcher,
    Fletcher,
    Shepherd,
    Mason,
    Cartographer,
    Fisher,
    Tanner,
    Farm,
    Home,
    Pen,
}
use Lot::*;
impl Brush<'_> {
    fn abandoned(&self) -> bool {
        self.s.seed.rem_euclid(50) == 0
    }
    pub(super) fn village(&mut self) {
        let k = self.s.style.materials();
        let mut rng = random(self.s.seed as u32 as u64, 90301, self.s.x, self.s.z);
        // Keep the forge, library, church and food supply even in small villages.
        let mut jobs = [
            Armory,
            Tools,
            Butcher,
            Fletcher,
            Shepherd,
            Mason,
            Cartographer,
            Fisher,
            Tanner,
        ];
        for i in (1..jobs.len()).rev() {
            jobs.swap(i, rng.next_bounded_i32((i + 1) as i32) as usize);
        }
        let mut lots = [
            Forge, Library, Church, Farm, Pen, Home, Home, Home, jobs[0], jobs[1], jobs[2],
            jobs[3], jobs[4], jobs[5], jobs[6], Farm,
        ];
        let count = 12 + rng.next_bounded_i32(5) as usize;
        for i in (1..count).rev() {
            lots.swap(i, rng.next_bounded_i32((i + 1) as i32) as usize);
        }
        let road = if self.s.style == Style::Desert {
            Block::SANDSTONE
        } else {
            Block::DIRT_PATH
        };
        self.platform(0, 0, 29, 1, road.clone());
        self.platform(0, 0, 1, 26, road.clone());
        let plots = super::jigsaw::streets(self.s.seed, count);
        for side in [-1, 1] {
            for direction in [-1, 1] {
                let extent = plots
                    .iter()
                    .filter(|p| p.side == side && p.lane > 0 && p.x.signum() == direction)
                    .map(|p| p.x.abs())
                    .max()
                    .unwrap_or(0);
                if extent > 0 {
                    let r = (extent + 1) / 2;
                    self.platform(direction * r, side * 18, r, 0, road.clone());
                }
            }
        }
        for (i, plot) in plots.into_iter().enumerate() {
            let super::jigsaw::Plot { x, z, side, lane } = plot;
            // Each lot including roof overhang stays inside its own 13-block envelope.
            let lot = lots[i];
            let middle = (lane + z.abs()) / 2;
            self.platform(x, side * middle, 0, middle - lane, road.clone());
            match lot {
                Farm => self.field(&k, x, z, side),
                Pen => self.pen(x, z, side),
                _ => self.house(&k, x, z, side, lot, rng.next_bounded_i32(3)),
            }
        }
        self.platform(
            0,
            0,
            4,
            3,
            if self.s.style == Style::Desert {
                Block::CUT_SANDSTONE
            } else {
                Block::COBBLESTONE
            },
        );
        // An inset well with a covered bucket and a meeting bell beside the road.
        self.fill([-1, 1, -1], [1, 1, 1], Block::STONE_BRICKS);
        self.set(0, 1, 0, Block::WATER);
        for dx in [-1, 1] {
            for dz in [-1, 1] {
                self.fill([dx, 2, dz], [dx, 3, dz], Block::OAK_FENCE);
            }
        }
        self.fill([-2, 4, -2], [2, 4, 2], k.roof.clone());
        self.set(0, 3, 0, Block::CHAIN);
        self.set(3, 1, 0, Block::BELL);
        if !self.abandoned() {
            self.mark(-3, 1, 0, "iron_golem");
        }
        self.mark(2, 1, 2, "cat");
        for x in [-15, 15] {
            for d in [-1, 1] {
                self.platform(x, 2 * d, 0, 0, Block::COBBLESTONE);
                self.fill([x, 1, 2 * d], [x, 3, 2 * d], Block::OAK_FENCE);
                self.set(x, 4, 2 * d, Block::LANTERN);
            }
        }
    }
    fn field(&mut self, k: &Kit, x: i32, z: i32, d: i32) {
        self.platform(x, z, 5, 4, k.beam.clone());
        self.fill([x - 4, 0, z - 3], [x + 4, 0, z + 3], Block::FARMLAND);
        let soil = Block::FARMLAND;
        let wet = soil
            .with_property_values(soil.default_state_id, &[("moisture", "7")])
            .unwrap_or(soil.default_state_id);
        for a in -4i32..=4 {
            for b in -3..=3 {
                if a == 0 {
                    self.set(x, 0, z + b, Block::WATER);
                    continue;
                }
                self.id(x + a, 0, z + b, wet);
                let crop = match (self.s.seed.wrapping_add(a)).rem_euclid(4) {
                    0 => Block::CARROTS,
                    1 => Block::POTATOES,
                    _ => Block::WHEAT,
                };
                let age = (self.s.seed.wrapping_add(31 * a + b).rem_euclid(6) + 2).to_string();
                self.id(
                    x + a,
                    1,
                    z + b,
                    crop.with_property_values(crop.default_state_id, &[("age", &age)])
                        .unwrap_or(crop.default_state_id),
                );
            }
        }
        self.set(x + 1, 1, z - 4 * d, Block::COMPOSTER);
        self.mark(
            x,
            1,
            z - 4 * d,
            if self.abandoned() {
                "zombie_villager"
            } else {
                "villager"
            },
        );
    }
    fn pen(&mut self, x: i32, z: i32, d: i32) {
        self.platform(x, z, 5, 4, Block::GRASS_BLOCK);
        for a in -5i32..=5 {
            for b in -4i32..=4 {
                if a.abs() != 5 && b.abs() != 4 {
                    continue;
                }
                let fence = Block::OAK_FENCE;
                let mut id = fence.default_state_id;
                for (dir, dx, dz) in [(0, 0, -1), (1, 1, 0), (2, 0, 1), (3, -1, 0)] {
                    let (u, v) = ((a + dx).abs(), (b + dz).abs());
                    if u <= 5 && v <= 4 && (u == 5 || v == 4) {
                        let side =
                            ["north", "east", "south", "west"][((dir + self.s.turn) % 4) as usize];
                        id = fence
                            .with_property_values(id, &[(side, "true")])
                            .unwrap_or(id);
                    }
                }
                self.id(x + a, 1, z + b, id);
            }
        }
        self.facing(
            x,
            1,
            z - d * 4,
            Block::OAK_FENCE_GATE,
            if d == 1 { 2 } else { 0 },
        );
        self.set(x + 3, 1, z + 2 * d, Block::HAY_BLOCK);
        for dx in [-2, 2] {
            self.mark(
                x + dx,
                1,
                z,
                if self.s.seed & 1 == 0 { "sheep" } else { "cow" },
            );
        }
    }

    fn house(&mut self, k: &Kit, x: i32, z: i32, d: i32, lot: Lot, variant: i32) {
        let (w, r, h) = match lot {
            Forge | Armory => (5, 4, 5),
            Library => (5, 3, 5),
            Church => (3, 4, 8),
            Home => (3 + variant % 2, 3, 4),
            _ => (4, 3 + variant % 2, 4),
        };
        let stone = if self.s.style == Style::Desert {
            Block::SANDSTONE
        } else {
            Block::COBBLESTONE
        };
        let wall = match lot {
            Forge | Church | Mason | Armory => stone.clone(),
            Home if variant == 2 => Block::WHITE_TERRACOTTA,
            _ => k.wall.clone(),
        };
        let dir = if d == 1 { 2 } else { 0 };
        let face = ["north", "east", "south", "west"][((dir + self.s.turn) % 4) as usize];
        self.platform(x, z, w, r, stone.clone());
        self.fill(
            [x - w + 1, 0, z - r + 1],
            [x + w - 1, 0, z + r - 1],
            if lot == Forge {
                Block::STONE_BRICKS
            } else {
                k.wall.clone()
            },
        );
        for j in [-1, 1] {
            self.fill(
                [x - w, 1, z + j * r],
                [x + w, h - 1, z + j * r],
                wall.clone(),
            );
            self.fill(
                [x + j * w, 1, z - r],
                [x + j * w, h - 1, z + r],
                wall.clone(),
            );
            for t in [-1, 1] {
                self.fill(
                    [x + j * w, 1, z + t * r],
                    [x + j * w, h - 1, z + t * r],
                    k.beam.clone(),
                );
                self.set(x + 2 * j, 2, z + t * r, Block::GLASS);
            }
            self.fill([x + j * w, 2, z - 1], [x + j * w, 2, z + 1], Block::GLASS);
        }
        if self.s.style == Style::Desert || lot == Church {
            self.fill(
                [x - w, h, z - r],
                [x + w, h, z + r],
                if lot == Church {
                    stone.clone()
                } else {
                    k.roof.clone()
                },
            );
            for a in [-w, w] {
                for b in [-r, r] {
                    self.set(x + a, h + 1, z + b, k.beam.clone());
                }
            }
            if lot == Church {
                for a in [-w, w] {
                    self.fill([x + a, h - 3, z - 1], [x + a, h - 2, z + 1], Block::GLASS);
                }
                self.fill([x - 2, 4, z - 2], [x + 2, 4, z + 2], Block::OAK_PLANKS);
                self.set(x, h + 1, z, Block::BELL);
            }
        } else {
            // The ridgeline runs front-to-back. Fill only the two gables.
            for offset in 0..=w {
                let height = h - 1 + offset;
                let span = w + 1 - offset;
                for edge in [-1, 1] {
                    for b in -r - 1..=r + 1 {
                        self.facing(
                            x + edge * span,
                            height,
                            z + b,
                            k.stairs.clone(),
                            if edge < 0 { 1 } else { 3 },
                        );
                    }
                    if offset > 0 {
                        self.fill(
                            [x - span + 1, height, z + edge * r],
                            [x + span - 1, height, z + edge * r],
                            wall.clone(),
                        );
                    }
                }
            }
            self.fill([x, h + w, z - r - 1], [x, h + w, z + r + 1], k.roof.clone());
            if self.s.style == Style::Snow {
                self.fill([x, h + w + 1, z - r], [x, h + w + 1, z + r], Block::SNOW);
            }
            self.fill([x - w + 1, h, z], [x + w - 1, h, z], k.beam.clone());
        }
        if self.abandoned() {
            self.clear([x, 1, z - d * r], [x, 2, z - d * r]);
            self.set(x + w - 1, h - 1, z, Block::COBWEB);
            self.set(x - w + 1, h - 1, z - d * (r - 1), Block::COBWEB);
        } else {
            for (part, y) in [("lower", 1), ("upper", 2)] {
                let id = k.door.with_property_values(
                    k.door.default_state_id,
                    &[
                        ("half", part),
                        ("facing", face),
                        ("hinge", if variant == 0 { "left" } else { "right" }),
                        ("open", "false"),
                        ("powered", "false"),
                    ],
                );
                if let Some(id) = id {
                    self.id(x, y, z - d * r, id);
                }
            }
            self.lamp(x, if lot == Church { 3 } else { h - 1 }, z);
        }
        let bed = match variant {
            0 => Block::WHITE_BED,
            1 => Block::YELLOW_BED,
            _ => Block::RED_BED,
        };
        for (part, b) in [("foot", r - 2), ("head", r - 1)] {
            if let Some(id) =
                bed.with_property_values(bed.default_state_id, &[("facing", face), ("part", part)])
            {
                self.id(x - w + 1, 1, z + d * b, id);
            }
        }
        let job = match lot {
            Forge => Block::GRINDSTONE,
            Tools => Block::SMITHING_TABLE,
            Armory => Block::BLAST_FURNACE,
            Fisher => Block::BARREL,
            Shepherd => Block::LOOM,
            Library => Block::LECTERN,
            Cartographer => Block::CARTOGRAPHY_TABLE,
            Church => Block::BREWING_STAND,
            Butcher => Block::SMOKER,
            Tanner => Block::CAULDRON,
            Mason => Block::STONECUTTER,
            Fletcher => Block::FLETCHING_TABLE,
            _ => Block::CRAFTING_TABLE,
        };
        self.facing(x + w - 1, 1, z, job, 3);
        let back = z + d * (r - 1);
        match lot {
            Forge | Armory | Tools => {
                // Stone apron with a sheltered anvil, open shop window and twin furnaces.
                let front = z - d * r;
                self.platform(x + 3, front - d, 1, 0, stone.clone());
                self.fill([x + 1, 2, front], [x + w - 1, 3, front], Block::AIR);
                self.fill(
                    [x + 1, 4, front - d],
                    [x + w - 1, 4, front - d],
                    Block::STONE_BRICKS,
                );
                self.set(x + 2, 1, front - d, Block::ANVIL);
                self.fill([x + 1, 1, back], [x + 2, h + w, back], Block::STONE_BRICKS);
                for dy in [1, 2] {
                    self.facing(x + 1, dy, back, Block::FURNACE, (dir + 2) % 4);
                }
                self.set(x + 2, 1, back - d, Block::LAVA_CAULDRON);
                self.set(x + 1, h + w + 1, back, Block::CAMPFIRE);
            }
            Library => {
                self.fill([x - 2, 1, back], [x + 3, 3, back], Block::BOOKSHELF);
                self.set(x + 1, 1, z, Block::OAK_STAIRS);
            }
            Church => {
                self.fill([x - 1, 1, back], [x + 1, 1, back], Block::STONE_BRICKS);
                self.set(x, 2, back, Block::POTTED_RED_TULIP);
            }
            Mason => {
                self.set(x + 1, 1, back, Block::STONE_BRICKS);
                self.set(x + 2, 1, back, Block::CHISELED_STONE_BRICKS);
            }
            Butcher => {
                self.set(x + 2, 1, back, Block::FURNACE);
                self.set(x + 1, 1, back, Block::CUT_SANDSTONE);
            }
            Fletcher => {
                self.set(x + 1, 1, back, Block::TARGET);
                self.set(x + 2, 1, back, Block::HAY_BLOCK);
            }
            Shepherd => {
                self.set(x + 1, 1, back, Block::WHITE_WOOL);
                self.set(x + 2, 1, back, Block::BLUE_WOOL);
            }
            Cartographer => {
                self.fill([x + 1, 1, back], [x + 2, 2, back], Block::BOOKSHELF);
            }
            Tanner => {
                self.set(x + 2, 1, back, Block::CAULDRON);
            }
            Fisher => {
                self.set(x + 1, 1, back, Block::BARREL);
            }
            _ => {
                self.facing(x + 1, 1, back, k.stairs.clone(), dir);
                self.set(x + 2, 1, back, Block::FLOWER_POT);
            }
        }
        // Keep the workstation within the existing villager job search radius.
        self.mark(
            x + 1,
            1,
            z - d,
            if self.abandoned() {
                "zombie_villager"
            } else {
                "villager"
            },
        );
        let kind = match lot {
            Forge => "weaponsmith",
            Armory => "armorer",
            Tools => "toolsmith",
            Library => "library",
            Church => "temple",
            Cartographer => "cartographer",
            Home if variant != 0 => "village",
            _ => return,
        };
        self.facing(x - w + 1, 1, z - d, Block::CHEST, 1);
        self.mark(x - w + 1, 1, z - d, kind);
    }
}
