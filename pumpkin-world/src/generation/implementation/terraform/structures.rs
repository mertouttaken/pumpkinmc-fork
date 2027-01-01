//! Region planning adapted from TG MegaChunk and StrongholdPopulator.
//! The anchor probe is pure terrain, never a Level lookup or another plan.
use super::*;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};
mod layout;
type Region = (i32, i32);
type Plan = Arc<OnceLock<Vec<Site>>>;
#[derive(Default)]
pub(super) struct Cache {
    entries: Mutex<HashMap<Region, Plan>>,
    rings: OnceLock<Vec<Region>>,
}
#[derive(Clone, Copy)]
pub(super) struct Site {
    kind: &'static str,
    style: layout::village::Style,
    x: i32,
    pub(super) y: i32,
    z: i32,
    turn: i32,
    seed: i32,
}
const SIZE: i32 = 12;
fn anchor(seed: u64, (a, b): Region) -> Vector2<i32> {
    let mut r = random(seed, 192774, a, b);
    Vector2::new(
        a * SIZE + 3 + r.next_bounded_i32(6),
        b * SIZE + 3 + r.next_bounded_i32(6),
    )
}
const TYPES: [&str; 15] = [
    "dungeon",
    "shipwreck",
    "igloo",
    "swamp_hut",
    "ruined_portal",
    "village",
    "mineshaft",
    "catacombs",
    "pyramid",
    "outpost",
    "monument",
    "ruins",
    "ancient_city",
    "stronghold",
    "trial_chambers",
];
impl Terrain {
    fn rings(&self) -> &[Region] {
        self.plans.rings.get_or_init(|| {
            let mut r = random(self.seed, 1, 1, 1);
            let mut out = Vec::new();
            for (i, count) in [3, 6, 10, 15, 21, 28, 36, 9].into_iter().enumerate() {
                let radius = (1408 + 3072 * i) as f64;
                let goal = out.len() + count;
                while out.len() < goal {
                    let angle = r.next_f64() * std::f64::consts::TAU;
                    let cell = |v: f64| ((v * radius) as i32).div_euclid(16 * SIZE);
                    let coord = (cell(angle.cos()), cell(angle.sin()));
                    if !out.contains(&coord) {
                        out.push(coord);
                    }
                }
            }
            out
        })
    }
    fn plan(&self, g: &VanillaGenerator, key: Region) -> Vec<Site> {
        let entry = {
            let mut cache = self.plans.entries.lock().unwrap_or_else(|e| e.into_inner());
            if cache.len() >= 512 && !cache.contains_key(&key) {
                cache.clear();
            }
            cache.entry(key).or_default().clone()
        };
        entry
            .get_or_init(|| {
                let p = anchor(self.seed, key);
                let probe = g.build(p, false);
                let solid = |x, z| {
                    (-63..=301)
                        .rev()
                        .find(|&y| {
                            get_state_by_state_id(state(&probe.blocks, x, y, z))
                                .is_some_and(|v| v.is_solid)
                        })
                        .unwrap_or(-64)
                };
                let h = solid(8, 8);
                let flat = [(1, 1), (14, 1), (1, 14), (14, 14)]
                    .into_iter()
                    .all(|(x, z)| (solid(x, z) - h).abs() <= 4);
                let name = &probe.generated_biomes[((h + 64) / 16) as usize];
                let roll = |salt| random(self.seed, salt, key.0, key.1).next_bounded_i32(100);
                let mut list = Vec::new();
                let mut add = |kind: &'static str, y: i32, salt: i32| {
                    if enabled(kind) {
                        list.push(Site {
                            kind,
                            style: layout::village::Style::at(name),
                            x: p.x * 16 + 8,
                            y,
                            z: p.z * 16 + 8,
                            turn: roll(salt + 1) % 4,
                            seed: random(self.seed, salt + 2, p.x, p.z).next_bounded_i32(i32::MAX),
                        });
                    }
                };
                // Disjoint vertical bands and a three-chunk margin between regions.
                if self.rings().contains(&key) {
                    add("stronghold", -38, 1771);
                } else if h > 0 {
                    if roll(123122) < 12 {
                        add("ancient_city", -46, 123122);
                    } else if roll(91829209) < 20 {
                        add("catacombs", -32, 91829209);
                    } else if roll(89451) < 30 {
                        add("trial_chambers", -28, 89451);
                    }
                }
                if h >= 41 {
                    if roll(12222) < 35 {
                        add("mineshaft", 12, 12222);
                    } else if roll(98741) < 40 {
                        add("dungeon", 20, 98741);
                    }
                }
                if flat && (34..=280).contains(&h) {
                    let ocean = name.contains("ocean")
                        || state(&probe.blocks, 8, h + 1, 8) == Block::WATER.default_state_id;
                    let s = roll(5112);
                    if ocean && h < 60 {
                        if h <= 46 && roll(92992) < 30 {
                            add("monument", h, 92992);
                        } else if s < 60 {
                            add("shipwreck", h, 4311);
                        } else {
                            add("ruins", h, 8044);
                        }
                    } else if !ocean && h >= 63 {
                        let (kind, salt) = if name.contains("desert") && s < 35 {
                            ("pyramid", 501)
                        } else if name.contains("swamp") && s < 40 {
                            ("swamp_hut", 502)
                        } else if (name.contains("snow") || name.contains("frozen")) && s < 40 {
                            ("igloo", 503)
                        } else if s < 42 {
                            ("village", 504)
                        } else if s < 55 {
                            ("outpost", 505)
                        } else if s < 72 {
                            ("ruined_portal", 506)
                        } else if s < 85 {
                            ("ruins", 507)
                        } else {
                            return list;
                        };
                        add(kind, h, salt);
                    }
                }
                list
            })
            .clone()
    }
    pub(super) fn sites(&self, g: &VanillaGenerator, p: Vector2<i32>) -> Vec<Site> {
        if !enabled("structures") {
            return vec![];
        }
        let key = (p.x.div_euclid(SIZE), p.z.div_euclid(SIZE));
        let a = anchor(self.seed, key);
        if (a.x - p.x).abs() > 2 || (a.z - p.z).abs() > 2 {
            return vec![];
        }
        self.plan(g, key)
            .into_iter()
            .filter(|s| {
                let r = match s.kind {
                    "village" | "mineshaft" | "ancient_city" => 32,
                    "stronghold" | "catacombs" | "trial_chambers" | "monument" => 22,
                    "pyramid" => 12,
                    _ => 7,
                };
                (p.x - a.x).abs() * 16 <= r + 8 && (p.z - a.z).abs() * 16 <= r + 8
            })
            .collect()
    }
    pub(in crate::generation::implementation) fn locate(
        &self,
        g: &VanillaGenerator,
        name: &str,
        o: Vector2<i32>,
    ) -> Option<[i32; 3]> {
        if !enabled("structures") || !enabled(name) || !TYPES.contains(&name) {
            return None;
        }
        let distance = |x: i32, z: i32| {
            (i64::from(x) - i64::from(o.x)).pow(2) + (i64::from(z) - i64::from(o.z)).pow(2)
        };
        let (a, b) = (o.x.div_euclid(192), o.z.div_euclid(192));
        let mut keys = if name == "stronghold" {
            self.rings().to_vec()
        } else {
            (a - 2..=a + 2)
                .flat_map(|x| (b - 2..=b + 2).map(move |z| (x, z)))
                .collect()
        };
        keys.sort_by_key(|&key| {
            let p = anchor(self.seed, key);
            distance(p.x * 16 + 8, p.z * 16 + 8)
        });
        keys.into_iter().find_map(|k| {
            self.plan(g, k)
                .iter()
                .find(|s| s.kind == name)
                .map(|s| [s.x, s.y, s.z])
        })
    }
}
