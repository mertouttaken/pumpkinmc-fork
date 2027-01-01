//! Original procedural rooms. All coordinates, including facings, are local to a site.
use super::*;
use crate::chunk::StructureMarker;
struct Brush<'a> {
    s: Site,
    p: Vector2<i32>,
    b: &'a mut ChunkBlocks,
    land: &'a [Surface; 256],
    markers: &'a mut Vec<StructureMarker>,
}
impl Site {
    pub(in crate::generation::implementation::terraform) fn draw(
        &self,
        p: Vector2<i32>,
        b: &mut ChunkBlocks,
        land: &[Surface; 256],
        markers: &mut Vec<StructureMarker>,
    ) {
        let mut w = Brush {
            s: *self,
            p,
            b,
            land,
            markers,
        };
        match self.kind {
            "village" => w.village(),
            "mineshaft" | "catacombs" | "stronghold" | "trial_chambers" | "ancient_city" => {
                w.underground()
            }
            "monument" | "pyramid" | "outpost" => w.landmark(),
            _ => w.small(),
        }
    }
}
impl Brush<'_> {
    fn local(&self, x: i32, z: i32) -> Option<(i32, i32)> {
        let (x, z) = match self.s.turn {
            0 => (x, z),
            1 => (-z, x),
            2 => (-x, -z),
            _ => (z, -x),
        };
        let (x, z) = (x + self.s.x - self.p.x * 16, z + self.s.z - self.p.z * 16);
        ((0..16).contains(&x) && (0..16).contains(&z)).then_some((x, z))
    }
    fn set(&mut self, x: i32, y: i32, z: i32, v: Block) {
        self.id(x, y, z, v.default_state_id);
    }
    fn id(&mut self, x: i32, y: i32, z: i32, id: u16) {
        if let Some((x, z)) = self.local(x, z) {
            let y = y + self.s.y;
            if (-64..320).contains(&y) {
                self.b.set_block(at(x, y, z), id);
            }
        }
    }
    fn facing(&mut self, x: i32, y: i32, z: i32, v: Block, dir: i32) {
        let face = ["north", "east", "south", "west"][((dir + self.s.turn) % 4) as usize];
        self.id(
            x,
            y,
            z,
            v.with_property_values(v.default_state_id, &[("facing", face)])
                .unwrap_or(v.default_state_id),
        );
    }
    fn fill(&mut self, [x, y, z]: [i32; 3], [a, b, c]: [i32; 3], v: Block) {
        for i in x..=a {
            for k in z..=c {
                if self.local(i, k).is_some() {
                    for j in y..=b {
                        self.id(i, j, k, v.default_state_id);
                    }
                }
            }
        }
    }
    fn platform(&mut self, x: i32, z: i32, r: i32, t: i32, v: Block) {
        for a in x - r..=x + r {
            for c in z - t..=z + t {
                if let Some((u, w)) = self.local(a, c) {
                    let d = self.land[index(u, w)].y - self.s.y;
                    // The surface includes water. Probe through it down to the
                    // first support, staying clear of the shallow room band.
                    for y in (27..self.s.y).rev() {
                        if get_state_by_state_id(state(self.b, u, y, w)).is_some_and(|s| s.is_solid)
                        {
                            break;
                        }
                        self.set(a, y - self.s.y, c, Block::COBBLESTONE);
                    }
                    if self.s.y >= 63 {
                        self.fill([a, 1, c], [a, (d + 11).max(3), c], Block::AIR);
                    }
                    self.id(a, 0, c, v.default_state_id);
                }
            }
        }
    }
    fn lamp(&mut self, x: i32, y: i32, z: i32) {
        let block = Block::LANTERN;
        self.id(
            x,
            y,
            z,
            block
                .with_property_values(block.default_state_id, &[("hanging", "true")])
                .unwrap_or(block.default_state_id),
        );
    }
    fn room(&mut self, x: i32, z: i32, r: i32, h: i32, v: Block) {
        self.fill([x - r, 0, z - r], [x + r, h, z + r], v);
        self.fill(
            [x - r + 1, 1, z - r + 1],
            [x + r - 1, h - 1, z + r - 1],
            Block::AIR,
        );
    }
    fn mark(&mut self, x: i32, y: i32, z: i32, kind: &str) {
        if let Some((u, w)) = self.local(x, z) {
            self.markers.push(StructureMarker {
                x: self.p.x * 16 + u,
                y: self.s.y + y,
                z: self.p.z * 16 + w,
                kind: kind.into(),
                seed: self.s.seed ^ (x * 7331 + z * 197 + y),
                stage: 0,
            });
        }
    }
    fn loot(&mut self, x: i32, y: i32, z: i32) {
        // Face the usable side toward the room interior before site rotation.
        let dir = if self.s.kind == "village" {
            1
        } else if x.abs() > z.abs() {
            if x < 0 { 1 } else { 3 }
        } else if z > 0 {
            0
        } else {
            2
        };
        let chest = Block::CHEST;
        let face = ["north", "east", "south", "west"][((dir + self.s.turn) % 4) as usize];
        let water = if self.s.y < 63 && matches!(self.s.kind, "shipwreck" | "monument" | "ruins") {
            "true"
        } else {
            "false"
        };
        let id = chest
            .with_property_values(
                chest.default_state_id,
                &[("facing", face), ("waterlogged", water), ("type", "single")],
            )
            .unwrap_or(chest.default_state_id);
        self.id(x, y, z, id);
        self.mark(x, y, z, self.s.kind);
    }
    fn spawn(&mut self, x: i32, z: i32) {
        self.set(x, 1, z, Block::SPAWNER);
        self.mark(x, 1, z, "spawner");
    }
    fn small(&mut self) {
        match self.s.kind {
            "dungeon" => {
                self.room(0, 0, 4, 5, Block::MOSSY_COBBLESTONE);
                self.spawn(0, 0);
                self.loot(-3, 1, 2);
                self.loot(3, 1, -2);
            }
            "shipwreck" => {
                for y in 0..4 {
                    for z in -6i32..=5 {
                        let width = (y + 1).min(7 - z.abs()).min(3);
                        for x in -width..=width {
                            if y == 0 || x.abs() == width || (y == 2 && z < 0) {
                                self.set(x, y, z, Block::DARK_OAK_PLANKS);
                            }
                        }
                    }
                }
                self.fill([0, 1, -2], [0, 7, -2], Block::SPRUCE_LOG);
                self.fill([-2, 6, -2], [2, 6, -2], Block::SPRUCE_LOG);
                self.loot(1, 3, -4);
            }
            "igloo" => {
                self.platform(0, 0, 4, 4, Block::SNOW_BLOCK);
                for x in -4..=4 {
                    for z in -4..=4 {
                        for y in 1..=5 {
                            let d = x * x + z * z + (y - 1) * (y - 1);
                            if (10..=19).contains(&d) {
                                self.set(x, y, z, Block::SNOW_BLOCK);
                            }
                        }
                    }
                }
                self.fill([0, 1, 3], [0, 2, 4], Block::AIR);
                self.set(2, 1, 0, Block::FURNACE);
                self.loot(-2, 1, 0);
            }
            "swamp_hut" => {
                self.platform(0, 0, 4, 4, Block::SPRUCE_PLANKS);
                self.room(0, 0, 3, 4, Block::SPRUCE_PLANKS);
                self.fill([0, 1, 3], [0, 2, 3], Block::AIR);
                self.set(2, 1, 1, Block::CAULDRON);
                self.loot(-2, 1, 0);
                self.mark(0, 1, 0, "witch");
            }
            "ruined_portal" => {
                self.platform(0, 0, 4, 3, Block::NETHERRACK);
                self.fill([-2, 0, 0], [2, 0, 0], Block::OBSIDIAN);
                self.fill([-2, 1, 0], [-2, 5, 0], Block::OBSIDIAN);
                self.fill([2, 1, 0], [2, 3, 0], Block::OBSIDIAN);
                self.set(-1, 5, 0, Block::CRYING_OBSIDIAN);
                self.set(-2, 6, 0, Block::GOLD_BLOCK);
                self.loot(3, 1, -2);
            }
            _ => {
                self.platform(0, 0, 5, 4, Block::MOSSY_STONE_BRICKS);
                for x in [-4, 4] {
                    for z in [-3, 3] {
                        self.fill(
                            [x, 1, z],
                            [x, if x == 4 { 4 } else { 2 }, z],
                            Block::CRACKED_STONE_BRICKS,
                        );
                    }
                }
                self.fill([4, 4, -3], [4, 4, 3], Block::STONE_BRICKS);
                self.loot(-3, 1, 2);
            }
        }
    }
    fn village(&mut self) {
        self.platform(0, 0, 26, 1, Block::DIRT_PATH);
        self.platform(0, 0, 1, 19, Block::DIRT_PATH);
        for (i, x) in [-17, 0, 17].into_iter().enumerate() {
            for d in [-1, 1] {
                let z = d * 11;
                self.platform(x, d * 4, 1, 3, Block::DIRT_PATH);
                self.platform(x, z, 5, 5, Block::COBBLESTONE);
                self.room(x, z, 4, 5, Block::OAK_PLANKS);
                for j in [-4, 4] {
                    for k in [-4, 4] {
                        self.fill([x + j, 1, z + k], [x + j, 4, z + k], Block::OAK_LOG);
                    }
                    self.fill([x + j, 2, z - 1], [x + j, 3, z + 1], Block::GLASS);
                }
                for a in -5i32..=5 {
                    let h = 5 + (5 - a.abs()) / 2;
                    self.fill([x + a, 5, z - 5], [x + a, h, z + 5], Block::SPRUCE_PLANKS);
                }
                // Place from the road toward the interior. Both halves share
                // the same rotated facing, hinge, power and open state.
                let face = ["north", "east", "south", "west"]
                    [((self.s.turn + if d > 0 { 2 } else { 0 }) % 4) as usize];
                let door = Block::OAK_DOOR;
                for (half, y) in [("lower", 1), ("upper", 2)] {
                    if let Some(id) = door.with_property_values(
                        door.default_state_id,
                        &[
                            ("half", half),
                            ("facing", face),
                            ("hinge", if d > 0 { "left" } else { "right" }),
                            ("powered", "false"),
                            ("open", "false"),
                        ],
                    ) {
                        self.id(x, y, z - d * 4, id);
                    }
                }
                self.set(
                    x + 3,
                    1,
                    z + d * 3,
                    [Block::COMPOSTER, Block::SMITHING_TABLE, Block::LECTERN][i].clone(),
                );
                self.lamp(x, 4, z);
                let bed = Block::RED_BED;
                for (part, offset) in [("foot", 2), ("head", 3)] {
                    if let Some(id) = bed.with_property_values(
                        bed.default_state_id,
                        &[("facing", face), ("part", part)],
                    ) {
                        self.id(x - 2, 1, z + d * offset, id);
                    }
                }
                self.loot(x - 3, 1, z);
                self.mark(x, 1, z, "villager");
            }
        }
        self.set(3, 1, 0, Block::BELL);
    }
    fn landmark(&mut self) {
        match self.s.kind {
            "outpost" => {
                self.platform(0, 0, 6, 6, Block::COBBLESTONE);
                self.room(0, 0, 4, 13, Block::DARK_OAK_PLANKS);
                for h in [4, 8, 12] {
                    self.fill([-3, h, -3], [3, h, 3], Block::SPRUCE_PLANKS);
                    self.fill([-2, h - 2, 4], [2, h - 1, 4], Block::AIR);
                }
                self.fill([-5, 13, -5], [5, 13, 5], Block::DARK_OAK_PLANKS);
                self.fill([0, 1, 4], [0, 2, 4], Block::AIR);
                for y in 1..=12 {
                    self.facing(0, y, -3, Block::LADDER, 2);
                }
                self.loot(2, 9, 1);
                self.mark(0, 9, 0, "pillager");
            }
            "pyramid" => {
                self.platform(0, 0, 11, 11, Block::SANDSTONE);
                for h in 1..=10 {
                    let r = 11 - h;
                    self.fill([-r, h, -r], [r, h, r], Block::CUT_SANDSTONE);
                }
                self.fill([-4, 1, -4], [4, 5, 4], Block::AIR);
                self.fill([-1, 1, 4], [1, 3, 10], Block::AIR);
                for x in [-3, 3] {
                    for z in [-3, 3] {
                        self.set(x, 0, z, Block::ORANGE_TERRACOTTA);
                        self.loot(x, 1, z);
                    }
                }
                self.set(0, 0, 0, Block::BLUE_TERRACOTTA);
            }
            _ => {
                self.platform(0, 0, 17, 17, Block::PRISMARINE);
                for y in 1..=12 {
                    let r = 17 - y;
                    for d in [-r, r] {
                        self.fill([d, y, -r], [d, y, r], Block::PRISMARINE_BRICKS);
                        self.fill([-r, y, d], [r, y, d], Block::PRISMARINE_BRICKS);
                    }
                }
                self.fill([-5, 12, -5], [5, 12, 5], Block::DARK_PRISMARINE);
                for x in [-4, 4] {
                    for z in [-4, 4] {
                        self.fill([x, 1, z], [x, 11, z], Block::DARK_PRISMARINE);
                        self.set(x, 6, z, Block::SEA_LANTERN);
                    }
                }
                self.fill([-2, 1, 10], [2, 4, 17], Block::WATER);
                self.fill([-1, 1, -1], [1, 2, 1], Block::GOLD_BLOCK);
                self.loot(2, 1, 0);
                self.mark(-2, 3, 0, "guardian");
            }
        }
    }

    fn underground(&mut self) {
        let kind = self.s.kind;
        let wall = match kind {
            "ancient_city" => Block::DEEPSLATE_BRICKS,
            "mineshaft" => Block::OAK_PLANKS,
            "catacombs" => Block::MOSSY_STONE_BRICKS,
            "trial_chambers" => Block::TUFF_BRICKS,
            _ => Block::STONE_BRICKS,
        };
        let reach = match kind {
            "mineshaft" | "ancient_city" => 24,
            _ => 15,
        };
        for d in [-reach, reach] {
            self.room(d, 0, 5, 6, wall.clone());
            self.room(0, d, 5, 6, wall.clone());
        }
        self.room(0, 0, 7, 8, wall.clone());
        for d in -reach..=reach {
            for a in -2i32..=2 {
                for h in 0..=4 {
                    let id = if h == 0 {
                        wall.default_state_id
                    } else if a.abs() == 2 || h == 4 {
                        if kind == "mineshaft" && d % 4 != 0 {
                            continue;
                        }
                        if d.abs() <= 6 || d.abs() >= reach - 4 {
                            continue;
                        }
                        wall.default_state_id
                    } else {
                        0
                    };
                    self.id(a, h, d, id);
                    self.id(d, h, a, id);
                }
            }
            if kind == "mineshaft" {
                let rail = Block::RAIL;
                let shape = if self.s.turn % 2 == 0 {
                    "north_south"
                } else {
                    "east_west"
                };
                self.id(
                    0,
                    1,
                    d,
                    rail.with_property_values(rail.default_state_id, &[("shape", shape)])
                        .unwrap_or(rail.default_state_id),
                );
            }
        }
        for d in [-reach, reach] {
            self.loot(d + 3, 1, 3);
            self.lamp(3, 5, d);
            match kind {
                "stronghold" => {
                    for a in [-4, 4] {
                        self.fill([d + a, 1, -4], [d + a, 3, 4], Block::BOOKSHELF);
                    }
                }
                "catacombs" => {
                    self.spawn(2, d);
                    self.fill([d - 3, 1, -3], [d + 3, 1, -3], Block::BONE_BLOCK);
                }
                "ancient_city" => {
                    self.fill([-4, 0, d - 4], [4, 0, d + 4], Block::SCULK);
                    self.set(0, 1, d, Block::SCULK_SHRIEKER);
                    self.set(2, 1, d, Block::SCULK_SENSOR);
                }
                "mineshaft" => {
                    self.set(2, 2, d, Block::COBWEB);
                    self.spawn(3, d);
                }
                _ => {
                    self.fill([-4, 0, d - 4], [4, 0, d + 4], Block::CUT_COPPER);
                }
            }
        }
        match kind {
            "stronghold" => {
                for a in -1..=1 {
                    self.facing(a, 1, -2, Block::END_PORTAL_FRAME, 2);
                    self.facing(a, 1, 2, Block::END_PORTAL_FRAME, 0);
                    self.facing(2, 1, a, Block::END_PORTAL_FRAME, 3);
                    self.facing(-2, 1, a, Block::END_PORTAL_FRAME, 1);
                }
                self.fill([-1, 0, -1], [1, 0, 1], Block::LAVA);
                self.spawn(4, 0);
            }
            "trial_chambers" => {
                for x in [-5, 5] {
                    for z in [-5, 5] {
                        self.fill([x, 1, z], [x, 7, z], Block::CHISELED_COPPER);
                        self.set(x, 4, z, Block::SEA_LANTERN);
                    }
                }
                self.set(0, 1, 0, Block::TRIAL_SPAWNER);
                self.mark(0, 1, 0, "trial");
            }
            "ancient_city" => {
                for x in [-4, 4] {
                    self.fill([x, 1, 0], [x, 6, 0], Block::REINFORCED_DEEPSLATE);
                }
                self.fill([-4, 7, 0], [4, 7, 0], Block::REINFORCED_DEEPSLATE);
            }
            _ => {}
        }
    }
}
