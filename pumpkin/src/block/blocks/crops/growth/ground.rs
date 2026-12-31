use super::*;
use pumpkin_data::tag::Tagable;
use std::collections::HashSet;

fn grass_plant(biome: &str) -> &'static Block {
    let mut rng = rand::thread_rng();
    if !rng.gen_ratio(1, 8) {
        return if biome.contains("taiga") && rng.gen_ratio(1, 3) {
            &Block::FERN
        } else {
            &Block::SHORT_GRASS
        };
    }
    match biome.trim_start_matches("minecraft:") {
        "swamp" | "mangrove_swamp" => &Block::BLUE_ORCHID,
        "cherry_grove" => &Block::PINK_PETALS,
        "flower_forest" | "meadow" => [
            &Block::ALLIUM,
            &Block::CORNFLOWER,
            &Block::AZURE_BLUET,
            &Block::OXEYE_DAISY,
            &Block::RED_TULIP,
            &Block::LILY_OF_THE_VALLEY,
        ][rng.gen_range(0..6)],
        "plains" | "sunflower_plains" => [
            &Block::POPPY,
            &Block::DANDELION,
            &Block::CORNFLOWER,
            &Block::OXEYE_DAISY,
        ][rng.gen_range(0..4)],
        _ if rng.gen_bool(0.5) => &Block::DANDELION,
        _ => &Block::POPPY,
    }
}

async fn grass(plan: &mut Growth, w: &World, p: BlockPos) -> Option<()> {
    // A walk can enter another section. Cache its palette without holding admin locks across reads.
    let mut biomes = HashMap::new();
    let mut visited = HashSet::new();
    // Stay on connected turf, including one-block steps. Never jump over a gap.
    'walk: for attempt in 0..128 {
        let mut base = p;
        for _ in 0..attempt / 16 {
            let delta = || rand::thread_rng().gen_range(-1..=1);
            let next = base.offset(Vector3::new(delta(), 0, delta()));
            let mut found = false;
            for candidate in [next, next.up(), next.down()] {
                if plan
                    .read(w, candidate)
                    .await
                    .and_then(Block::from_state_id)
                    .is_some_and(|b| b.name == "grass_block")
                {
                    base = candidate;
                    found = true;
                    break;
                }
            }
            if !found {
                continue 'walk;
            }
            let Some(id) = plan.read(w, base.up()).await else {
                continue 'walk;
            };
            if !get_state_by_state_id(id)?.air && Block::from_state_id(id)?.name != "short_grass" {
                continue 'walk;
            }
        }
        if !visited.insert(base) {
            continue;
        }
        let at = base.up();
        let Some(id) = plan.read(w, at).await else {
            continue;
        };
        if get_state_by_state_id(id)?.air {
            let (chunk, _) = at.chunk_and_chunk_relative_position();
            let section = (at.0.y.div_euclid(16) + 4) as usize;
            let biome = match biomes.entry((chunk, section)) {
                std::collections::hash_map::Entry::Occupied(v) => v.into_mut(),
                std::collections::hash_map::Entry::Vacant(v) => {
                    let admin = w.admin.read().await;
                    let name = admin
                        .chunk_biomes
                        .get(&chunk)
                        .and_then(|ids| ids.get(section))
                        .and_then(|id| pumpkin_registry::SYNCED_REGISTRIES.biome_name(*id))
                        .unwrap_or("plains");
                    v.insert(name.to_owned())
                }
            };
            plan.writes.push((at, grass_plant(biome).default_state_id));
        } else if Block::from_state_id(id)?.name == "short_grass"
            && rand::thread_rng().gen_ratio(1, 10)
            && plan.air(w, at.up()).await
        {
            plan.double(at, Block::TALL_GRASS);
        }
    }
    Some(())
}

pub(super) async fn scatter(plan: &mut Growth, w: &World, p: BlockPos, b: &Block) -> Option<()> {
    if !plan.air(w, p.up()).await {
        return None;
    }
    if b.name == "grass_block" {
        return grass(plan, w, p).await;
    }
    let nether = b.name.ends_with("_nylium");
    let pale = b.name == "pale_moss_block";
    let radius = || {
        if nether {
            2
        } else {
            rand::thread_rng().gen_range(2..=3)
        }
    };
    let (rx, rz): (i32, i32) = (radius(), radius());
    for x in -rx..=rx {
        for z in -rz..=rz {
            if (x.abs() == rx && z.abs() == rz)
                || ((x.abs() == rx || z.abs() == rz) && rand::thread_rng().gen_bool(0.25))
            {
                continue;
            }
            let center = p.offset(Vector3::new(x, 0, z));
            let reach = if nether { 1 } else { 5 };
            for dy in std::iter::once(0).chain((1..=reach).flat_map(|n| [n, -n])) {
                let base = center.offset(Vector3::new(0, dy, 0));
                let Some(soil) = plan.read(w, base).await.and_then(Block::from_state_id) else {
                    break;
                };
                if nether {
                    if soil.id != b.id || !plan.air(w, base.up()).await {
                        continue;
                    }
                    if rand::thread_rng().gen_bool(0.65) {
                        let plant = match (b.name, rand::thread_rng().gen_range(0..10)) {
                            ("crimson_nylium", 0) => Block::CRIMSON_FUNGUS,
                            ("crimson_nylium", 1) => Block::WARPED_FUNGUS,
                            ("crimson_nylium", _) => Block::CRIMSON_ROOTS,
                            (_, 0) => Block::WARPED_FUNGUS,
                            (_, 1) => Block::CRIMSON_ROOTS,
                            (_, 2..=4) => Block::NETHER_SPROUTS,
                            _ => Block::WARPED_ROOTS,
                        };
                        plan.writes.push((base.up(), plant.default_state_id));
                    }
                    break;
                }
                if soil.is_tagged_with("minecraft:moss_replaceable") != Some(true)
                    || soil.name.starts_with("cave_vines")
                    || !plan.air(w, base.up()).await
                {
                    continue;
                }
                if soil.id != b.id {
                    plan.writes.push((base, b.default_state_id));
                }
                if rand::thread_rng().gen_bool(0.6) {
                    let at = base.up();
                    let roll = rand::thread_rng().gen_range(0..100);
                    if pale {
                        if roll < 35 {
                            plan.writes
                                .push((at, Block::PALE_MOSS_CARPET.default_state_id));
                        }
                    } else if roll < 10 && plan.air(w, at.up()).await {
                        plan.double(at, Block::TALL_GRASS);
                    } else {
                        let block = match roll {
                            10..=13 => Block::AZALEA,
                            14 => Block::FLOWERING_AZALEA,
                            15..=39 => Block::MOSS_CARPET,
                            _ => Block::SHORT_GRASS,
                        };
                        plan.writes.push((at, block.default_state_id));
                    }
                }
                break;
            }
        }
    }
    Some(())
}
