//! Original procedural rooms. All coordinates, including facings, are local to a site.
use super::*;
pub(super) mod village;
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
            "mansion" => w.mansion(),
            "fortress"
            | "bastion_remnant"
            | "nether_fossil"
            | "end_city"
            | "arena"
            | "ruined_portal_nether" => w.outer(),
            "trail_ruins" => w.trail(),
            "buried_treasure" => w.chest(0, 0, 0, 0, "buried_treasure"),
            "jungle_pyramid" => w.temple(),
            "village" => w.village(),
            "shipwreck" => w.shipwreck(),
            "monument" => w.monument(),
            "ruins" => w.ocean_ruins(),
            "mineshaft" => w.mine(),
            "ancient_city" => w.city(),
            "stronghold" => w.fortress(),
            "trial_chambers" => w.trials(),
            "catacombs" => w.catacombs(),
            "dungeon" => w.dungeon(),
            "pyramid" => w.pyramid(),
            "outpost" => w.outpost(),
            "swamp_hut" => w.hut(),
            "igloo" => w.igloo(),
            "ruined_portal" => w.portal(),
            _ => {}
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
                rewarded: Vec::new(),
                x: self.p.x * 16 + u,
                y: self.s.y + y,
                z: self.p.z * 16 + w,
                kind: kind.into(),
                seed: self.s.seed ^ (x * 7331 + z * 197 + y),
                stage: 0,
            });
        }
    }
    fn chest(&mut self, x: i32, y: i32, z: i32, dir: i32, table: &str) {
        let block = Block::CHEST;
        let face = ["north", "east", "south", "west"][((dir + self.s.turn) % 4) as usize];
        let wet = if matches!(self.s.kind, "shipwreck" | "ruins" | "ruined_portal")
            && self.s.y + y <= 62
        {
            "true"
        } else {
            "false"
        };
        let id = block
            .with_property_values(
                block.default_state_id,
                &[("facing", face), ("waterlogged", wet)],
            )
            .unwrap_or(block.default_state_id);
        self.id(x, y, z, id);
        self.mark(x, y, z, table);
    }
    fn spawner(&mut self, x: i32, y: i32, z: i32, kind: &str) {
        self.set(x, y, z, Block::SPAWNER);
        self.mark(x, y, z, kind);
    }
    fn variant(&self, x: i32, z: i32, limit: i32) -> i32 {
        random(self.s.seed as u64, 12771, x, z).next_bounded_i32(limit)
    }
    fn clear(&mut self, a: [i32; 3], b: [i32; 3]) {
        self.fill(a, b, Block::AIR);
    }
    fn stone_wall(&mut self, a: [i32; 3], b: [i32; 3]) {
        for x in a[0]..=b[0] {
            for z in a[2]..=b[2] {
                if self.local(x, z).is_none() {
                    continue;
                }
                for y in a[1]..=b[1] {
                    let block = match self.variant(x + 71 * y, z, 10) {
                        0 | 1 => Block::MOSSY_STONE_BRICKS,
                        2 => Block::CRACKED_STONE_BRICKS,
                        _ => Block::STONE_BRICKS,
                    };
                    self.set(x, y, z, block);
                }
            }
        }
    }
}
mod depths;
mod heritage;
mod jigsaw;
mod ocean;
mod outer;
mod surface;
