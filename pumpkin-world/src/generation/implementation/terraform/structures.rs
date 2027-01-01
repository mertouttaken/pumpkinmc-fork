//! Java 1.21.4 structure-set spacing with Pumpkin terrain and procedural rooms.
//! No live world queries. Candidate selection and locate share the same probes.
use super::*;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};
mod layout;
pub(crate) mod realms;
type Key = (&'static str, i32, i32);
#[derive(Default)]
pub(super) struct Cache {
    entries: Mutex<HashMap<Key, Arc<OnceLock<Option<Site>>>>>,
    rings: OnceLock<Vec<(i32, i32)>>,
}
#[derive(Clone, Copy)]
pub(super) struct Site {
    kind: &'static str,
    style: layout::village::Style,
    warm: bool,
    variant: &'static str,
    x: i32,
    pub(super) y: i32,
    z: i32,
    turn: i32,
    seed: i32,
}
// Name, spacing, separation, salt, maximum horizontal extent in blocks.
// Earlier entries win conflicts within a vertical band. The two local
// decorators use custom grids because they have no random-spread set.
type Spec = (&'static str, i32, i32, i32, i32);
const BASE: [Spec; 19] = [
    ("stronghold", 0, 0, 0, 32),
    ("ancient_city", 24, 8, 20083232, 39),
    ("trial_chambers", 34, 12, 94251327, 32),
    ("catacombs", 28, 10, 91829209, 22),
    ("mineshaft", 1, 0, 0, 32),
    ("dungeon", 6, 2, 98741, 6),
    ("monument", 32, 5, 10387313, 29),
    ("village", 34, 8, 10387312, 32),
    ("pyramid", 32, 8, 14357617, 12),
    ("swamp_hut", 32, 8, 14357620, 7),
    ("igloo", 32, 8, 14357618, 7),
    ("outpost", 32, 8, 165745296, 22),
    ("shipwreck", 24, 4, 165745295, 16),
    ("ruins", 20, 8, 14357621, 16),
    ("mansion", 80, 20, 10387319, 25),
    ("jungle_pyramid", 32, 8, 14357619, 9),
    ("trail_ruins", 34, 8, 83469867, 14),
    ("buried_treasure", 1, 0, 10387320, 1),
    ("ruined_portal", 40, 15, 34222645, 9),
];
// Validate all configured overrides before publishing a single immutable snapshot.
static SETS: LazyLock<[Spec; 19]> = LazyLock::new(|| {
    load_spreads().unwrap_or_else(|e| {
        log::error!("Ignoring generation pack overrides: {e}");
        BASE
    })
});
fn load_spreads() -> Result<[Spec; 19], String> {
    let cfg = &pumpkin_config::BASIC_CONFIG;
    let mut result = BASE;
    if cfg.generation_packs.is_empty() {
        return Ok(result);
    }
    let root = cfg
        .get_world_path()
        .join("datapacks")
        .canonicalize()
        .map_err(|e| e.to_string())?;
    for pack in &cfg.generation_packs {
        if pack.is_empty()
            || !pack
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
            || pack == "."
            || pack == ".."
        {
            return Err("invalid pack name".into());
        }
        let base = root.join(pack).canonicalize().map_err(|e| e.to_string())?;
        if !base.starts_with(&root) || !base.is_dir() {
            return Err("invalid generation directory".into());
        }
        for spec in &mut result {
            let key = match spec.0 {
                "village" => "villages",
                "pyramid" => "desert_pyramids",
                "igloo" => "igloos",
                "outpost" => "pillager_outposts",
                "monument" => "ocean_monuments",
                "mansion" => "woodland_mansions",
                "shipwreck" => "shipwrecks",
                "ruins" => "ocean_ruins",
                "ruined_portal" => "ruined_portals",
                "ancient_city" => "ancient_cities",
                "swamp_hut" => "swamp_huts",
                "jungle_pyramid" => "jungle_temples",
                "trail_ruins" => "trail_ruins",
                "trial_chambers" => "trial_chambers",
                _ => continue,
            };
            let path = base
                .join("data/minecraft/worldgen/structure_set")
                .join(format!("{key}.json"));
            if !path.try_exists().map_err(|e| e.to_string())? {
                continue;
            }
            let path = path.canonicalize().map_err(|e| e.to_string())?;
            let meta = path.metadata().map_err(|e| e.to_string())?;
            if !path.starts_with(&base) || !meta.is_file() || meta.len() > 1048576 {
                return Err(format!("invalid file {key}"));
            }
            let data: serde_json::Value =
                serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
            let placement = &data["placement"];
            let number = |k: &str| {
                placement[k]
                    .as_i64()
                    .and_then(|n| i32::try_from(n).ok())
                    .ok_or_else(|| format!("bad {key}.{k}"))
            };
            let (size, gap, salt) = (number("spacing")?, number("separation")?, number("salt")?);
            if placement["type"].as_str() != Some("minecraft:random_spread")
                || !(1..=4096).contains(&size)
                || !(0..size).contains(&gap)
                || salt < 0
            {
                return Err(format!("invalid placement for {key}"));
            }
            spec.1 = size;
            spec.2 = gap;
            spec.3 = salt;
        }
    }
    Ok(result)
}
fn band(i: usize) -> u8 {
    match i {
        0..=3 => 0,
        4..=5 => 1,
        _ => 2,
    }
}
fn active(name: &str) -> bool {
    enabled(name) && (name != "catacombs" || pumpkin_config::BASIC_CONFIG.terraform_catacombs)
}
fn spread(seed: u64, (kind, size, gap, salt, _): Spec, x: i32, z: i32) -> (i32, i32) {
    let mix = seed
        .wrapping_add((x as u64).wrapping_mul(341873128712))
        .wrapping_add((z as u64).wrapping_mul(132897987541))
        .wrapping_add(salt as u64);
    let mut rng = LegacyRand::from_seed(mix);
    let mut offset = || {
        let a = rng.next_bounded_i32(size - gap);
        if matches!(kind, "monument" | "mansion" | "end_city") {
            (a + rng.next_bounded_i32(size - gap)) / 2
        } else {
            a
        }
    };
    (x * size + offset(), z * size + offset())
}
impl Terrain {
    fn rings(&self) -> &[(i32, i32)] {
        self.plans.rings.get_or_init(|| {
            let mut r = LegacyRand::from_seed(self.seed);
            let mut out = Vec::with_capacity(128);
            let mut angle = r.next_f64() * std::f64::consts::TAU;
            for (i, n) in [3, 6, 10, 15, 21, 28, 36, 9].into_iter().enumerate() {
                for _ in 0..n {
                    let radius = 128. + 192. * i as f64 + (r.next_f64() - 0.5) * 80.;
                    out.push((
                        (angle.cos() * radius).round() as i32,
                        (angle.sin() * radius).round() as i32,
                    ));
                    angle += std::f64::consts::TAU / n as f64;
                    let _ = r.next_i64();
                }
                angle += r.next_f64() * std::f64::consts::TAU;
            }
            out
        })
    }
    fn near(&self, spec: Spec, x: i32, z: i32, r: i32) -> Vec<(i32, i32)> {
        let (kind, size, _, _, _) = spec;
        let inside = |(a, b): (i32, i32)| {
            (x - a).abs() <= r && (z - b).abs() <= r && a.abs() < 1874997 && b.abs() < 1874997
        };
        if size == 0 {
            return self
                .rings()
                .iter()
                .copied()
                .filter(|&p| inside(p))
                .collect();
        }
        let mut out = Vec::new();
        let mut random_seed = LegacyRand::from_seed(self.seed);
        let (m, n) = (random_seed.next_i64(), random_seed.next_i64());
        for a in (x - r).div_euclid(size)..=(x + r).div_euclid(size) {
            for b in (z - r).div_euclid(size)..=(z + r).div_euclid(size) {
                if kind == "buried_treasure"
                    && LegacyRand::from_seed(
                        self.seed
                            .wrapping_add((a as u64).wrapping_mul(341873128712))
                            .wrapping_add((b as u64).wrapping_mul(132897987541))
                            .wrapping_add(10387320),
                    )
                    .next_f32()
                        >= 0.01
                {
                    continue;
                }
                let p = if kind == "mineshaft" {
                    let seed = self.seed
                        ^ ((a as i64).wrapping_mul(m) as u64)
                        ^ ((b as i64).wrapping_mul(n) as u64);
                    if LegacyRand::from_seed(seed).next_f64() >= 0.004 {
                        continue;
                    }
                    (a, b)
                } else {
                    spread(self.seed, spec, a, b)
                };
                if kind == "outpost" {
                    let mut trial =
                        LegacyRand::from_seed(self.seed ^ ((p.0 >> 4) ^ ((p.1 >> 4) << 4)) as u64);
                    let _ = trial.next_i32();
                    if trial.next_bounded_i32(5) != 0 {
                        continue;
                    }
                }
                if inside(p) {
                    out.push(p);
                }
            }
        }
        out
    }
    // Raw terrain eligibility never recursively resolves other reservations.
    fn probe(&self, g: &VanillaGenerator, spec: Spec, (x, z): (i32, i32)) -> Option<Site> {
        let (kind, _, _, salt, _) = spec;
        let entry = {
            let mut cache = self.plans.entries.lock().unwrap_or_else(|e| e.into_inner());
            if cache.len() >= 1024 {
                cache.clear();
            }
            cache.entry((kind, x, z)).or_default().clone()
        };
        *entry.get_or_init(|| {
            let mut rng = random(self.seed, salt, x, z);
            let turn = rng.next_bounded_i32(4);
            let seed = rng.next_bounded_i32(i32::MAX);
            let mut site = Site {
                kind,
                style: layout::village::Style::Plains,
                warm: false,
                variant: "",
                x: x * 16 + if kind == "buried_treasure" { 9 } else { 8 },
                y: 0,
                z: z * 16 + if kind == "buried_treasure" { 9 } else { 8 },
                turn,
                seed,
            };
            // Deep starts are below the surface, even under the ocean.
            match kind {
                "stronghold" => {
                    site.y = -38;
                    return Some(site);
                }
                "trial_chambers" => {
                    site.y = -40 + rng.next_bounded_i32(21);
                    return Some(site);
                }
                "catacombs" => {
                    site.y = -35;
                    return Some(site);
                }
                _ => {}
            }
            let c = g.build(Vector2::new(x, z), false);
            let floor = |a, b| {
                (-63..=301)
                    .rev()
                    .find(|&y| {
                        get_state_by_state_id(state(&c.blocks, a, y, b))
                            .is_some_and(|v| v.is_solid && !v.is_liquid)
                    })
                    .unwrap_or(-64)
            };
            let h = if kind == "buried_treasure" {
                floor(9, 9)
            } else {
                floor(8, 8)
            };
            let name =
                c.generated_biomes[((h + 64) / 16) as usize].trim_start_matches("minecraft:");
            let water = state(&c.blocks, 8, h + 1, 8) == Block::WATER.default_state_id;
            let flat = |limit: i32| {
                [(1, 1), (14, 1), (1, 14), (14, 14)]
                    .into_iter()
                    .all(|(a, b)| (floor(a, b) - h).abs() <= limit)
            };
            let ocean = name.contains("ocean");
            site.style = layout::village::Style::at(name);
            site.warm = name.contains("warm") || name.contains("lukewarm");
            site.variant = match kind {
                "mineshaft" if name.contains("badlands") => "mineshaft_mesa",
                "shipwreck" if name.contains("beach") => "shipwreck_beached",
                "ruins" if site.warm => "ocean_ruin_warm",
                "ruins" => "ocean_ruin_cold",
                "ruined_portal" if ocean => "ruined_portal_ocean",
                "ruined_portal" if name.contains("jungle") => "ruined_portal_jungle",
                "ruined_portal" if name.contains("swamp") => "ruined_portal_swamp",
                "ruined_portal" if name == "desert" => "ruined_portal_desert",
                "ruined_portal" if h > 100 => "ruined_portal_mountain",
                "village" => match name {
                    "desert" => "village_desert",
                    "taiga" => "village_taiga",
                    "snowy_plains" => "village_snowy",
                    "savanna" => "village_savanna",
                    _ => "village_plains",
                },
                _ => "",
            };
            site.y = match kind {
                "mineshaft" if site.variant == "mineshaft_mesa" && h > 62 => h - 7,
                "buried_treasure" if name.contains("beach") && h > 40 => h - 2,
                "ruined_portal" if ocean && h > 24 => h,
                "mansion" if name == "dark_forest" && (63..265).contains(&h) && flat(12) => h,
                "jungle_pyramid"
                    if matches!(name, "jungle" | "bamboo_jungle")
                        && (63..275).contains(&h)
                        && flat(9) =>
                {
                    h
                }
                "trail_ruins"
                    if (63..275).contains(&h)
                        && matches!(
                            name,
                            "taiga"
                                | "snowy_taiga"
                                | "old_growth_pine_taiga"
                                | "old_growth_spruce_taiga"
                                | "old_growth_birch_forest"
                                | "jungle"
                        ) =>
                {
                    h - 6
                }
                "ancient_city"
                    if c.generated_biomes
                        .iter()
                        .take(4)
                        .any(|n| n.ends_with("deep_dark")) =>
                {
                    -51
                }
                "mineshaft" if h > 24 => -1 + rng.next_bounded_i32(15),
                "dungeon" if h > 28 => 8 + rng.next_bounded_i32(13),
                _ if !(33..=279).contains(&h) => return None,
                "monument" if ocean && name.contains("deep") && water && h <= 40 => h,
                "shipwreck" if (ocean && water && h <= 58) || name.contains("beach") => h,
                "ruins" if ocean && water && h <= 58 => h,
                "swamp_hut" if name == "swamp" && flat(5) => h.max(62),
                "ruined_portal" if h >= 58 && flat(7) => h,
                _ if water || h < 62 || !flat(5) => return None,
                "pyramid" if name == "desert" => h,
                "igloo" if matches!(name, "snowy_plains" | "snowy_taiga" | "snowy_slopes") => h,
                "village"
                    if matches!(
                        name,
                        "desert" | "plains" | "snowy_plains" | "taiga" | "savanna" | "meadow"
                    ) =>
                {
                    h
                }
                "outpost"
                    if matches!(
                        name,
                        "desert"
                            | "plains"
                            | "snowy_plains"
                            | "taiga"
                            | "savanna"
                            | "grove"
                            | "meadow"
                    ) || name.ends_with("_peaks") =>
                {
                    h
                }
                _ => return None,
            };
            Some(site)
        })
    }
    fn resolve(&self, g: &VanillaGenerator, i: usize, p: (i32, i32)) -> Option<Site> {
        let spec = SETS[i];
        let site = self.probe(g, spec, p)?;
        for (j, &other) in SETS[..=i].iter().enumerate() {
            if band(i) != band(j) || !active(other.0) {
                continue;
            }
            let r = if spec.0 == "outpost" && other.0 == "village" {
                10
            } else {
                (spec.4 + other.4) / 16
            };
            for q in self.near(other, p.0, p.1, r) {
                if j == i && q >= p {
                    continue;
                }
                if self.probe(g, other, q).is_some() {
                    return None;
                }
            }
        }
        Some(site)
    }
    pub(super) fn sites(&self, g: &VanillaGenerator, p: Vector2<i32>) -> Vec<Site> {
        let mut list = Vec::new();
        if enabled("structures") {
            for (i, &spec) in SETS.iter().enumerate() {
                if !active(spec.0) {
                    continue;
                }
                for q in self.near(spec, p.x, p.z, (spec.4 + 8) / 16) {
                    if let Some(site) = self.resolve(g, i, q) {
                        list.push(site);
                    }
                }
            }
        }
        list
    }
    pub(in crate::generation::implementation) fn locate(
        &self,
        g: &VanillaGenerator,
        name: &str,
        o: Vector2<i32>,
    ) -> Option<[i32; 3]> {
        let requested = name;
        let name = match name {
            "woodland_mansion" => "mansion",
            "jungle_temple" => "jungle_pyramid",
            "mineshaft_mesa" => "mineshaft",
            "village_desert" | "village_plains" | "village_taiga" | "village_snowy"
            | "village_savanna" => "village",
            "ruined_portal_ocean"
            | "ruined_portal_desert"
            | "ruined_portal_jungle"
            | "ruined_portal_swamp"
            | "ruined_portal_mountain" => "ruined_portal",
            "desert_pyramid" => "pyramid",
            "pillager_outpost" => "outpost",
            "ocean_monument" => "monument",
            "ocean_ruin" | "ocean_ruin_warm" | "ocean_ruin_cold" => "ruins",
            "shipwreck_beached" => "shipwreck",
            other => other,
        };
        if !enabled("structures") || !active(name) {
            return None;
        }
        let i = SETS.iter().position(|s| s.0 == name)?;
        let spec = SETS[i];
        let mut keys = self.near(
            spec,
            o.x.div_euclid(16),
            o.z.div_euclid(16),
            match name {
                "stronghold" => 2048,
                "mineshaft" | "buried_treasure" => 64,
                "outpost" => 384,
                _ => spec.1 * 4,
            },
        );
        keys.sort_by_key(|&(x, z)| {
            (i64::from(x) * 16 + 8 - i64::from(o.x)).pow(2)
                + (i64::from(z) * 16 + 8 - i64::from(o.z)).pow(2)
        });
        keys.into_iter().take(48).find_map(|k| {
            self.resolve(g, i, k)
                .filter(|s| {
                    !matches!(
                        requested,
                        "mineshaft_mesa"
                            | "ocean_ruin_warm"
                            | "ocean_ruin_cold"
                            | "shipwreck_beached"
                    ) && !requested.starts_with("village_")
                        && !requested.starts_with("ruined_portal_")
                        || s.variant == requested
                })
                .map(|s| [s.x, s.y, s.z])
        })
    }
}
