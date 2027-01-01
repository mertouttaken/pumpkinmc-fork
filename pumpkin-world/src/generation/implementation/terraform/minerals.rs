//! Rust adaptation of TerraformGenerator OrePopulator, TerraformPopulator and
//! TConfig (Apache-2.0). See THIRD_PARTY/TerraformGenerator. Replay overlapping
//! origins without reading neighbor chunks or advancing the surface RNG.
use super::*;

#[derive(Clone, Copy)]
enum Region {
    Any,
    Badlands,
    Mountains,
}

struct Deposit {
    stone: u16,
    deep: u16,
    chance: i32,
    volume: i32,
    attempts: i32,
    low: i32,
    peak: Option<i32>,
    high: i32,
    region: Region,
}

macro_rules! deposit {
    ($normal:ident,$deep:ident,$chance:literal,$size:literal,$count:literal,$lo:expr,$peak:expr,$hi:literal,$region:ident) => {
        Deposit {
            stone: Block::$normal.default_state_id,
            deep: Block::$deep.default_state_id,
            chance: $chance,
            volume: $size,
            attempts: $count,
            low: $lo,
            peak: $peak,
            high: $hi,
            region: Region::$region,
        }
    };
}

// Stable order also determines priority where multiple veins overlap.
#[rustfmt::skip]
const DEPOSITS: &[Deposit] = &[
    deposit!(DEEPSLATE,DEEPSLATE,80,45,50,0,None,15,Any),
    deposit!(TUFF,TUFF,40,30,50,-63,None,10,Any),
    deposit!(COPPER_ORE,DEEPSLATE_COPPER_ORE,40,10,45,-16,Some(48),104,Any),
    deposit!(COAL_ORE,DEEPSLATE_COAL_ORE,50,25,115,5,Some(96),256,Any),
    deposit!(IRON_ORE,DEEPSLATE_IRON_ORE,50,10,73,-64,Some(16),256,Any),
    deposit!(GOLD_ORE,DEEPSLATE_GOLD_ORE,40,10,15,-64,Some(-16),32,Any),
    deposit!(GOLD_ORE,DEEPSLATE_GOLD_ORE,40,10,15,-64,Some(32),256,Badlands),
    deposit!(DIAMOND_ORE,DEEPSLATE_DIAMOND_ORE,30,7,16,-64,Some(-64),16,Any),
    deposit!(EMERALD_ORE,DEEPSLATE_EMERALD_ORE,30,7,3,-16,Some(12),256,Mountains),
    deposit!(LAPIS_ORE,DEEPSLATE_LAPIS_ORE,30,6,40,-64,Some(0),64,Any),
    deposit!(REDSTONE_ORE,DEEPSLATE_REDSTONE_ORE,40,10,15,-64,Some(-32),16,Any),
    deposit!(GRAVEL,GRAVEL,75,45,100,-64,None,300,Any),
    deposit!(ANDESITE,ANDESITE,80,45,110,-64,None,300,Any),
    deposit!(DIORITE,DIORITE,80,45,110,-64,None,300,Any),
    deposit!(GRANITE,GRANITE,80,45,110,-64,None,300,Any),
];

impl Region {
    fn accepts(self, biome: Biome) -> bool {
        use Biome::*;
        match self {
            Self::Any => true,
            Self::Badlands => matches!(biome, Badlands | ErodedBadlands | WoodedBadlands),
            Self::Mountains => matches!(
                biome,
                JaggedPeaks
                    | StonyPeaks
                    | FrozenPeaks
                    | SnowySlopes
                    | WindsweptHills
                    | WindsweptForest
                    | WindsweptGravellyHills
                    | Grove
                    | Meadow
            ),
        }
    }
}

pub(super) fn populate(
    terrain: &Terrain,
    pos: Vector2<i32>,
    b: &mut ChunkBlocks,
    land: &[Surface; 256],
) {
    for (slot, rule) in DEPOSITS.iter().enumerate() {
        if !matches!(rule.region, Region::Any) && !land.iter().any(|s| rule.region.accepts(s.biome))
        {
            continue;
        }
        let salt = 7118794 + slot as i32;
        for dx in -1..=1 {
            for dz in -1..=1 {
                let mut rng = random(terrain.seed, salt, pos.x + dx, pos.z + dz);
                for _ in 0..rule.attempts {
                    if rng.next_bounded_i32(100) >= rule.chance {
                        continue;
                    }
                    let x = 16 * dx + rng.next_bounded_i32(16);
                    let z = 16 * dz + rng.next_bounded_i32(16);
                    let y = rule.low + rng.next_bounded_i32(rule.high - rule.low + 1);
                    if let Some(peak) = rule.peak {
                        let span = (peak - rule.low).max(rule.high - peak);
                        let threshold = 100 - ((y - peak).abs() * 100 + span / 2) / span;
                        if rng.next_bounded_i32(100) >= threshold {
                            continue;
                        }
                    }
                    // Consume every random draw before any destination-local tests.
                    let fraction = rng.next_f64();
                    // Maximum radius is cbrt(45 * 3 / (4*pi)) * sqrt(1.7) < 3.
                    if !(-2..=17).contains(&x) || !(-2..=17).contains(&z) {
                        continue;
                    }
                    let min = rule.volume / 2;
                    let size = f64::from(min) + fraction * f64::from(rule.volume - min);
                    let radius_sq = (size * 0.75 / std::f64::consts::PI).cbrt().powi(2);
                    let reach = (radius_sq * 1.7).sqrt().floor() as i32;
                    for a in (x - reach).max(0)..=(x + reach).min(15) {
                        for c in (z - reach).max(0)..=(z + reach).min(15) {
                            let column = land[index(a, c)];
                            if column.y < y - reach || !rule.region.accepts(column.biome) {
                                continue;
                            }
                            let horizontal = (a - x).pow(2) + (c - z).pow(2);
                            for h in (y - reach).max(-63)..=(y + reach).min(column.y) {
                                let d2 = f64::from(horizontal + (h - y).pow(2));
                                if d2 > radius_sq * 1.7 {
                                    continue;
                                }
                                let host = state(b, a, h, c);
                                let replacement = if host == Block::STONE.default_state_id {
                                    rule.stone
                                } else if host == Block::DEEPSLATE.default_state_id {
                                    rule.deep
                                } else {
                                    continue;
                                };
                                if host == replacement {
                                    continue;
                                }
                                if d2 > radius_sq * 0.3 {
                                    let n = terrain.mineral_noise.get([
                                        f64::from(pos.x * 16 + a) * 0.09,
                                        f64::from(h) * 0.09,
                                        f64::from(pos.z * 16 + c) * 0.09,
                                    ]);
                                    if d2 > radius_sq * (1. + 0.7 * n.clamp(-1., 1.)) {
                                        continue;
                                    }
                                }
                                b.set_block(at(a, h, c), replacement);
                            }
                        }
                    }
                }
            }
        }
    }
}
