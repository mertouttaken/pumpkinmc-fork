//! Rust adaptation of Hex27/TerraformGenerator (Apache-2.0).
//! See THIRD_PARTY/TerraformGenerator for attribution and modification details.
//! Retains Pumpkin's noise, caves and biome sampler. All writes are chunk-local.
mod caves;
mod geode;
mod landscape;
mod minerals;
pub(crate) mod structures;
mod woodland;
fn enabled(key: &str) -> bool {
    if pumpkin_config::BASIC_CONFIG.vanilla_terrain_profile
        && matches!(key, "camp" | "landscape" | "catacombs" | "caves")
    {
        return false;
    }
    !pumpkin_config::BASIC_CONFIG
        .terraform_disabled_features
        .iter()
        .any(|v| v.eq_ignore_ascii_case(key))
}
use super::*;
use crate::block::registry::get_state_by_state_id;
use ::noise::{NoiseFn, OpenSimplex, Perlin};
use pumpkin_data::{block::Block, chunk::Biome};
use pumpkin_util::random::{RandomImpl, legacy_rand::LegacyRand};
use std::sync::LazyLock;

pub(super) struct Terrain {
    seed: u64,
    plans: structures::Cache,
    climate: landscape::Climate,
    caves: caves::Caves,
    core: OpenSimplex,
    attrition: Perlin,
    mineral_noise: OpenSimplex,
}

fn sample(noise: &impl NoiseFn<f64, 2>, x: i32, z: i32, mut frequency: f64, octaves: usize) -> f64 {
    let mut weight = 1.;
    let mut total = 0.;
    let mut value = 0.;
    for _ in 0..octaves {
        value += weight * noise.get([f64::from(x) * frequency, f64::from(z) * frequency]);
        total += weight;
        frequency *= 2.;
        weight *= 0.5;
    }
    value / total
}

// TerraformWorld.getHashedRand(long, int, int), including Java overflow and
// Objects.hash(Long, Integer, Integer). No dependence on chunk scheduling.
fn random(seed: u64, a: i32, b: i32, c: i32) -> LegacyRand {
    let mut hash = 1_i32;
    for value in [
        (seed ^ (seed >> 32)) as i32,
        b.wrapping_mul(127),
        c.wrapping_mul(773),
    ] {
        hash = hash.wrapping_mul(31).wrapping_add(value);
    }
    LegacyRand::from_seed((11 * i64::from(a) + i64::from(hash)) as u64)
}

fn at(x: i32, y: i32, z: i32) -> ChunkRelativeBlockCoordinates {
    debug_assert!((0..16).contains(&x) && (0..16).contains(&z) && (-64..320).contains(&y));
    Vector3::new(x, y, z).into()
}
fn state(b: &ChunkBlocks, x: i32, y: i32, z: i32) -> u16 {
    b.get_block(at(x, y, z)).unwrap_or(0)
}
fn put(b: &mut ChunkBlocks, x: i32, y: i32, z: i32, block: Block) {
    b.set_block(at(x, y, z), block.default_state_id);
}
fn index(x: i32, z: i32) -> usize {
    (z * 16 + x) as usize
}

#[derive(Clone, Copy)]
struct Surface {
    y: i32,
    biome: Biome,
}

impl Terrain {
    pub(super) fn new(seed: u64) -> Self {
        Self {
            seed,
            plans: Default::default(),
            climate: landscape::Climate::new(seed),
            caves: caves::Caves::new(seed),
            core: OpenSimplex::new(seed as u32),
            mineral_noise: OpenSimplex::new(
                ((seed ^ (seed >> 32)) as u32)
                    .wrapping_add(31)
                    .wrapping_mul(31)
                    .wrapping_add(7118794),
            ),
            attrition: Perlin::new((seed as u32).wrapping_add(113)),
        }
    }

    // HeightMap.CORE and ATTRITION, applied as a tapered delta rather than
    // replacing the Overworld density field or cutting through its aquifers.
    fn relief(&self, x: i32, y: i32, z: i32) -> i32 {
        let core = 7. + 10. * sample(&self.core, x, z, 0.003, 2);
        let plateau = if core > 10. {
            10. + (core - 10.) * 0.1
        } else {
            core
        };
        let detail = (14. * sample(&self.attrition, x, z, 0.02, 4)).max(0.);
        let taper = (f64::from((y - 63).min(100 - y)) / 8.).clamp(0., 1.);
        ((plateau - 7. + detail) * 0.45 * taper)
            .round()
            .clamp(-3., 5.) as i32
    }

    pub(super) fn populate(
        &self,
        chunk: &mut ChunkData,
        proto: &ProtoChunk<'_>,
        generator: &VanillaGenerator,
        finish: bool,
    ) {
        let pos = chunk.position;
        let ox = pos.x * 16;
        let oz = pos.z * 16;
        let biome = |x: i32, y: i32, z: i32| {
            proto.get_biome(&Vector3::new((ox + x) >> 2, y >> 2, (oz + z) >> 2))
        };
        chunk.generated_biomes = (0..crate::chunk::SUBCHUNKS_COUNT)
            .map(|i| biome(8, i as i32 * 16 - 56, 8).registry_name().to_owned())
            .collect();
        let shape = enabled("landscape");
        let b = &mut chunk.blocks;
        let mut land = [Surface {
            y: -65,
            biome: Biome::Plains,
        }; 256];
        for z in 0..16 {
            for x in 0..16 {
                let Some(mut y) = (-64..320).rev().find(|&y| {
                    let id = state(b, x, y, z);
                    id != 0 && get_state_by_state_id(id).is_some_and(|s| !s.air)
                }) else {
                    continue;
                };
                let kind = biome(x, y, z);
                let top = state(b, x, y, z);
                let grassy = top == Block::GRASS_BLOCK.default_state_id;
                if shape
                    && (64..100).contains(&y)
                    && (grassy
                        || top == Block::SAND.default_state_id
                        || top == Block::RED_SAND.default_state_id)
                {
                    let delta = self.relief(ox + x, y, oz + z);
                    let dest = y + delta;
                    // Never expose a void or liquid beneath a lowered surface.
                    if delta != 0
                        && (dest.min(y) - 1..y).all(|h| {
                            get_state_by_state_id(state(b, x, h, z))
                                .is_some_and(|s| s.is_solid && !s.is_liquid)
                        })
                    {
                        for h in dest.min(y)..=dest.max(y) {
                            let id = if h > dest {
                                0
                            } else if h == dest {
                                top
                            } else if grassy {
                                Block::DIRT.default_state_id
                            } else {
                                top
                            };
                            b.set_block(at(x, h, z), id);
                        }
                        y = dest;
                    }
                }
                land[index(x, z)] = Surface { y, biome: kind };
            }
        }
        if shape {
            landscape::shape(self, pos, b, &mut land);
        }
        if enabled("caves") {
            self.caves.carve(pos, b, &mut land);
        }
        // Keep section summaries for old readers and planning probes.
        let center = land[index(8, 8)];
        if center.y >= -64 {
            let original = biome(8, center.y, 8);
            if center.biome != original {
                for name in &mut chunk.generated_biomes[((center.y + 64) / 16) as usize..] {
                    if name == original.registry_name() {
                        *name = center.biome.registry_name().to_owned();
                    }
                }
                chunk.generated_biomes[((center.y + 64) / 16) as usize] =
                    center.biome.registry_name().to_owned();
            }
        }
        if !finish {
            return;
        }
        if enabled("dense_biomes") {
            let extra = &mut chunk.generation;
            extra.cells.reserve(1536);
            for y in (-64..320).step_by(4) {
                for z in (2..16).step_by(4) {
                    for x in (2..16).step_by(4) {
                        let g = land[index(x, z)];
                        let mut k = biome(x, y, z);
                        if g.y >= -64 && y + 3 >= g.y && (y <= g.y || k == biome(x, g.y, z)) {
                            k = g.biome;
                        }
                        let name = k.registry_name();
                        let id =
                            extra
                                .palette
                                .iter()
                                .position(|s| s == name)
                                .unwrap_or_else(|| {
                                    extra.palette.push(name.to_owned());
                                    extra.palette.len() - 1
                                });
                        extra.cells.push(id as i32);
                    }
                }
            }
        }
        let sites = self.sites(generator, pos);
        if enabled("caves") {
            self.caves.decorate(self.seed, pos, b, &land, proto);
        }
        if enabled("geodes") {
            geode::populate(self.seed, pos, b, &land);
        }
        if enabled("minerals") {
            minerals::populate(self, pos, b, &land);
        }
        for kind in [Feature::Well, Feature::Camp] {
            if sites.iter().any(|s| s.y > 40)
                || !enabled(match kind {
                    Feature::Well => "well",
                    Feature::Camp => "camp",
                })
            {
                continue;
            }
            if let Some((x, z)) = kind.candidate(self.seed, pos) {
                let ground = land[index(x, z)];
                if kind.accepts(ground.biome) && suitable(b, &land, x, z, kind) {
                    let mut rng = random(
                        self.seed,
                        match kind {
                            Feature::Well => 189821,
                            Feature::Camp => 61287433,
                        },
                        pos.x,
                        pos.z,
                    );
                    match kind {
                        Feature::Well => {
                            well(b, x, ground.y, z, ground.biome != Biome::Desert, &mut rng)
                        }
                        Feature::Camp => camp(b, x, ground.y, z, &mut rng),
                    }
                }
            }
        }
        if enabled("woodland") {
            decorate(b, &land, random(self.seed, 37651, pos.x, pos.z));
            woodland::populate(b, &land, random(self.seed, 764523, pos.x, pos.z));
        }
        if shape {
            landscape::shore_plants(b, &land, random(self.seed, 281376, pos.x, pos.z));
        }
        for site in &sites {
            site.draw(pos, b, &land, &mut chunk.generation.markers);
        }
        // Tallest canopy is ten blocks above the trunk base, with one block of slope.
        for z in 0..16 {
            for x in 0..16 {
                let i = index(x, z);
                let mut surface = -65;
                let mut motion = -65;
                for y in (-64..=if sites.is_empty() {
                    (land[i].y + 11).min(319)
                } else {
                    319
                })
                    .rev()
                {
                    let id = state(b, x, y, z);
                    if id == 0 {
                        continue;
                    }
                    let Some(s) = get_state_by_state_id(id) else {
                        continue;
                    };
                    if s.air {
                        continue;
                    }
                    if surface == -65 {
                        surface = y;
                    }
                    if s.is_solid
                        || s.is_liquid
                        || id == Block::OAK_LEAVES.default_state_id
                        || !crate::block::registry::collision_shapes(id)
                            .unwrap_or_default()
                            .is_empty()
                    {
                        motion = y;
                        break;
                    }
                }
                chunk.heightmap.set_column(i, surface, motion);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Feature {
    Well,
    Camp,
}
impl Feature {
    fn accepts(self, b: Biome) -> bool {
        use Biome::*;
        match self {
            Self::Well => matches!(b, Desert | Badlands | ErodedBadlands),
            Self::Camp => matches!(
                b,
                Jungle
                    | SparseJungle
                    | CherryGrove
                    | FlowerForest
                    | Forest
                    | Meadow
                    | Taiga
                    | Savanna
                    | SnowyTaiga
            ),
        }
    }
    fn candidate(self, seed: u64, pos: Vector2<i32>) -> Option<(i32, i32)> {
        let (salt, roll, threshold) = match self {
            Self::Well => (819227, 8291374, 3000),
            Self::Camp => (16782493, 857613244, 7000),
        };
        // Four 128-block biome sections per side, two independent attempts.
        let mx = pos.x.div_euclid(32);
        let mz = pos.z.div_euclid(32);
        for i in 1..=2 {
            let mut rng = random(seed, mx, mz, salt * i);
            let x = 51 + rng.next_bounded_i32(410);
            let z = 51 + rng.next_bounded_i32(410);
            if x / 16 == pos.x.rem_euclid(32)
                && z / 16 == pos.z.rem_euclid(32)
                && random(seed, pos.x, pos.z, roll).next_bounded_i32(10000) < threshold
            {
                // Retain a buffer so generation never mutates a loaded neighbor.
                return Some(((x % 16).clamp(4, 11), (z % 16).clamp(4, 11)));
            }
        }
        None
    }
}

fn suitable(b: &ChunkBlocks, land: &[Surface; 256], x: i32, z: i32, kind: Feature) -> bool {
    let y = land[index(x, z)].y;
    if !(63..=310).contains(&y) {
        return false;
    }
    for a in x - 3..=x + 3 {
        for c in z - 3..=z + 3 {
            let h = land[index(a, c)].y;
            if (h - y).abs() > 1 {
                return false;
            }
            let id = state(b, a, h, c);
            let valid = match kind {
                Feature::Well => [
                    Block::SAND,
                    Block::RED_SAND,
                    Block::TERRACOTTA,
                    Block::SANDSTONE,
                    Block::RED_SANDSTONE,
                ]
                .iter()
                .any(|v| v.default_state_id == id),
                Feature::Camp => [
                    Block::GRASS_BLOCK,
                    Block::DIRT,
                    Block::PODZOL,
                    Block::COARSE_DIRT,
                ]
                .iter()
                .any(|v| v.default_state_id == id),
            };
            if !valid || !get_state_by_state_id(state(b, a, h - 1, c)).is_some_and(|s| s.is_solid) {
                return false;
            }
        }
    }
    true
}

fn well(b: &mut ChunkBlocks, x: i32, y: i32, z: i32, red: bool, rng: &mut LegacyRand) {
    let stones = if red {
        [
            Block::RED_SANDSTONE,
            Block::CUT_RED_SANDSTONE,
            Block::SMOOTH_RED_SANDSTONE,
            Block::CHISELED_RED_SANDSTONE,
        ]
    } else {
        [
            Block::SANDSTONE,
            Block::CUT_SANDSTONE,
            Block::SMOOTH_SANDSTONE,
            Block::CHISELED_SANDSTONE,
        ]
    };
    let slab = if red {
        Block::RED_SANDSTONE_SLAB
    } else {
        Block::SANDSTONE_SLAB
    };
    for a in -3i32..=3 {
        for c in -3i32..=3 {
            let r = a.abs().max(c.abs());
            let tile = stones[rng.next_bounded_i32(4) as usize].clone();
            put(b, x + a, y, z + c, tile);
            put(b, x + a, y + 1, z + c, Block::AIR);
            if r == 2 {
                put(b, x + a, y + 1, z + c, slab.clone());
                if a.abs() == 2 && c.abs() == 2 {
                    for h in 1..=4 {
                        put(b, x + a, y + h, z + c, stones[1].clone());
                    }
                }
            }
            if r <= 2 {
                put(
                    b,
                    x + a,
                    y + 5,
                    z + c,
                    if r == 2 {
                        slab.clone()
                    } else {
                        stones[2].clone()
                    },
                );
            }
        }
    }
    let depth = 5 + rng.next_bounded_i32(6);
    for i in 0..=depth {
        for (a, c) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            put(b, x + a, y - i, z + c, stones[0].clone());
        }
        put(
            b,
            x,
            y - i,
            z,
            if i == depth {
                stones[0].clone()
            } else if i >= depth - 3 {
                Block::WATER
            } else {
                Block::CAVE_AIR
            },
        );
    }
}

fn camp(b: &mut ChunkBlocks, x: i32, y: i32, z: i32, rng: &mut LegacyRand) {
    let turn = rng.next_bounded_i32(4);
    let mut place = |a: i32, h: i32, c: i32, block: Block| {
        let (dx, dz) = match turn {
            0 => (a, c),
            1 => (-c, a),
            2 => (-a, -c),
            _ => (c, -a),
        };
        put(b, x + dx, y + h, z + dz, block);
    };
    let wool = if rng.next_bool() {
        Block::BROWN_WOOL
    } else {
        Block::GREEN_WOOL
    };
    for a in -3..=3 {
        for c in -3..=3 {
            place(
                a,
                0,
                c,
                if rng.next_bounded_i32(4) == 0 {
                    Block::DIRT
                } else {
                    Block::COARSE_DIRT
                },
            );
            place(a, 1, c, Block::AIR);
        }
    }
    for c in -3..=0 {
        for a in -2i32..=2 {
            let h = 3 - a.abs();
            place(
                a,
                h,
                c,
                if c == -3 {
                    Block::WHITE_WOOL
                } else {
                    wool.clone()
                },
            );
            if c == -3 {
                for row in 1..h {
                    place(a, row, c, wool.clone());
                }
            }
        }
    }
    place(0, 0, 2, Block::COAL_BLOCK);
    for (a, c) in [(1, 2), (-1, 2), (0, 1), (0, 3)] {
        place(a, 1, c, Block::COBBLESTONE_SLAB);
    }
    place(2, 1, 2, Block::OAK_LOG);
    place(2, 2, 2, Block::LANTERN);
    place(-2, 1, 2, Block::CRAFTING_TABLE);
}

fn decorate(b: &mut ChunkBlocks, land: &[Surface; 256], mut rng: LegacyRand) {
    static LEAVES: LazyLock<[u16; 6]> = LazyLock::new(|| {
        std::array::from_fn(|i| {
            let block = Block::OAK_LEAVES;
            block
                .with_property_values(
                    block.default_state_id,
                    &[("distance", &(i + 1).to_string())],
                )
                .unwrap_or(block.default_state_id)
        })
    });
    // Trees precede ground cover. Reject any occupied canopy, including a roof.
    for _ in 0..6 {
        let x = 2 + rng.next_bounded_i32(12);
        let z = 2 + rng.next_bounded_i32(12);
        let Surface { y, biome } = land[index(x, z)];
        if !(63..=310).contains(&y)
            || !matches!(
                biome,
                Biome::Forest | Biome::FlowerForest | Biome::Plains | Biome::Meadow
            )
            || (matches!(biome, Biome::Plains | Biome::Meadow) && rng.next_bounded_i32(24) != 0)
            || state(b, x, y, z) != Block::GRASS_BLOCK.default_state_id
        {
            continue;
        }
        let h = 4 + rng.next_bounded_i32(3);
        if !(x - 2..=x + 2).all(|a| {
            (z - 2..=z + 2).all(|c| {
                (land[index(a, c)].y - y).abs() <= 1
                    && (2..=h + 1).all(|dy| state(b, a, y + dy, c) == 0)
            })
        }) || state(b, x, y + 1, z) != 0
        {
            continue;
        }
        put(b, x, y, z, Block::DIRT);
        for dy in 1..=h {
            put(b, x, y + dy, z, Block::OAK_LOG);
        }
        for dy in h - 2..=h + 1 {
            let r = if dy >= h { 1i32 } else { 2 };
            for a in -r..=r {
                for c in -r..=r {
                    if a == 0 && c == 0 && dy <= h {
                        continue;
                    }
                    if a.abs() == r && c.abs() == r && (dy == h + 1 || rng.next_bool()) {
                        continue;
                    }
                    let distance = a.abs() + c.abs() + (dy - h).max(0);
                    b.set_block(at(x + a, y + dy, z + c), LEAVES[distance as usize - 1]);
                }
            }
        }
    }
    for z in 0..16 {
        for x in 0..16 {
            let Surface { y, biome } = land[index(x, z)];
            if !(63..=315).contains(&y) || state(b, x, y + 1, z) != 0 {
                continue;
            }
            let floor = state(b, x, y, z);
            if biome == Biome::Desert
                && floor == Block::SAND.default_state_id
                && rng.next_bounded_i32(80) == 0
            {
                if (1..15).contains(&x) && (1..15).contains(&z) && rng.next_bool() {
                    for h in 1..=1 + rng.next_bounded_i32(3) {
                        if ![(1, 0), (-1, 0), (0, 1), (0, -1)]
                            .iter()
                            .all(|&(a, c)| state(b, x + a, y + h, z + c) == 0)
                        {
                            break;
                        }
                        put(b, x, y + h, z, Block::CACTUS);
                    }
                } else {
                    put(b, x, y + 1, z, Block::DEAD_BUSH);
                }
            } else if floor == Block::GRASS_BLOCK.default_state_id
                && matches!(
                    biome,
                    Biome::Plains
                        | Biome::Forest
                        | Biome::FlowerForest
                        | Biome::Meadow
                        | Biome::SunflowerPlains
                )
                && rng.next_bounded_i32(10) == 0
            {
                put(
                    b,
                    x,
                    y + 1,
                    z,
                    match rng.next_bounded_i32(10) {
                        0 => Block::POPPY,
                        1 => Block::DANDELION,
                        2 => Block::CORNFLOWER,
                        3 => Block::OXEYE_DAISY,
                        _ => Block::SHORT_GRASS,
                    },
                );
            }
        }
    }
}
