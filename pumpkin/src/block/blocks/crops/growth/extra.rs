use super::*;
use pumpkin_data::tag::Tagable;

async fn extend_vine(plan: &mut Growth, w: &World, mut tip: BlockPos, up: bool) -> Option<()> {
    let (head, body) = if up {
        (Block::TWISTING_VINES, Block::TWISTING_VINES_PLANT)
    } else {
        (Block::WEEPING_VINES, Block::WEEPING_VINES_PLANT)
    };
    let next = |at: BlockPos| if up { at.up() } else { at.down() };
    let id = loop {
        let id = plan.read(w, tip).await?;
        let b = Block::from_state_id(id)?;
        if b.id == head.id {
            break id;
        }
        if b.id != body.id {
            return None;
        }
        tip = next(tip);
    };
    let mut age = prop(&head, id, "age").parse::<u8>().ok()?;
    let mut chance = 1.;
    while rand::thread_rng().gen_bool(chance) && plan.air(w, next(tip)).await {
        plan.writes.push((tip, body.default_state_id));
        tip = next(tip);
        age = (age + 1).min(25);
        chance *= 0.826;
    }
    if plan.writes.is_empty() {
        return None;
    }
    plan.writes
        .push((tip, state(&head, id, &[("age", &age.to_string())])));
    Some(())
}

async fn pickles(plan: &mut Growth, w: &World, p: BlockPos, id: u16) -> Option<()> {
    let b = Block::SEA_PICKLE;
    if prop(&b, id, "waterlogged") != "true"
        || Block::from_state_id(plan.read(w, p.down()).await?)?
            .is_tagged_with("minecraft:coral_blocks")
            != Some(true)
    {
        return None;
    }
    let mut changed = false;
    for x in -2i32..=2 {
        for z in -2i32..=2 {
            if x.abs() + z.abs() > 2 {
                continue;
            }
            let at = p.offset(Vector3::new(x, 0, z));
            if at == p {
                let full = state(&b, id, &[("pickles", "4")]);
                if full != id {
                    changed = true;
                    plan.writes.push((p, full));
                }
                continue;
            }
            if rand::random::<bool>()
                && plan.read(w, at).await == Some(Block::WATER.default_state_id)
                && plan
                    .read(w, at.down())
                    .await
                    .and_then(Block::from_state_id)
                    .is_some_and(|s| s.is_tagged_with("minecraft:coral_blocks") == Some(true))
            {
                let count = rand::thread_rng().gen_range(1..=4).to_string();
                plan.writes.push((
                    at,
                    state(
                        &b,
                        b.default_state_id,
                        &[("pickles", &count), ("waterlogged", "true")],
                    ),
                ));
                changed = true;
            }
        }
    }
    changed.then_some(())
}

pub(super) async fn fertilize(
    plan: &mut Growth,
    w: &World,
    p: BlockPos,
    b: &Block,
    id: u16,
) -> Option<()> {
    match b.name {
        "brown_mushroom" | "red_mushroom" | "crimson_fungus" | "warped_fungus" => {
            return mushroom(plan, w, p, b).await;
        }
        "big_dripleaf" | "big_dripleaf_stem" => {
            let mut top = p;
            let head = loop {
                let value = plan.read(w, top).await?;
                match Block::from_state_id(value)?.name {
                    "big_dripleaf" => break value,
                    "big_dripleaf_stem" => top = top.up(),
                    _ => return None,
                }
            };
            let above = plan.read(w, top.up()).await?;
            let wet = above == Block::WATER.default_state_id;
            if !wet && !get_state_by_state_id(above)?.air {
                return None;
            }
            let leaf = Block::BIG_DRIPLEAF;
            let stem = Block::BIG_DRIPLEAF_STEM;
            let facing = prop(&leaf, head, "facing");
            let water = prop(&leaf, head, "waterlogged");
            plan.writes.push((
                top,
                state(
                    &stem,
                    stem.default_state_id,
                    &[("facing", &facing), ("waterlogged", &water)],
                ),
            ));
            plan.writes.push((
                top.up(),
                state(
                    &leaf,
                    leaf.default_state_id,
                    &[
                        ("facing", &facing),
                        ("waterlogged", if wet { "true" } else { "false" }),
                    ],
                ),
            ));
        }
        "rooted_dirt" if plan.air(w, p.down()).await => plan
            .writes
            .push((p.down(), Block::HANGING_ROOTS.default_state_id)),
        "mangrove_leaves" if plan.air(w, p.down()).await => {
            let shoot = Block::MANGROVE_PROPAGULE;
            plan.writes.push((
                p.down(),
                state(
                    &shoot,
                    shoot.default_state_id,
                    &[("hanging", "true"), ("age", "0")],
                ),
            ));
        }
        "cave_vines" | "cave_vines_plant" if prop(b, id, "berries") == "false" => {
            plan.writes.push((p, state(b, id, &[("berries", "true")])))
        }
        "pink_petals" => {
            let count = prop(b, id, "flower_amount").parse::<u8>().ok()?;
            if count < 4 {
                plan.writes.push((
                    p,
                    state(b, id, &[("flower_amount", &(count + 1).to_string())]),
                ));
            } else {
                plan.flower = Some(Item::PINK_PETALS);
            }
        }
        "seagrass" if plan.read(w, p.up()).await? == Block::WATER.default_state_id => {
            plan.double(p, Block::TALL_SEAGRASS)
        }
        "sea_pickle" => return pickles(plan, w, p, id).await,
        "twisting_vines" | "twisting_vines_plant" => return extend_vine(plan, w, p, true).await,
        "weeping_vines" | "weeping_vines_plant" => return extend_vine(plan, w, p, false).await,
        "netherrack" if plan.air(w, p.up()).await => {
            let mut crimson = false;
            let mut warped = false;
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let at = p.offset(Vector3::new(dx, dy, dz));
                        if let Some(other) = plan.read(w, at).await.and_then(Block::from_state_id) {
                            crimson |= other.name == "crimson_nylium";
                            warped |= other.name == "warped_nylium";
                        }
                    }
                }
            }
            if !crimson && !warped {
                return None;
            }
            let soil = if crimson && (!warped || rand::random()) {
                Block::CRIMSON_NYLIUM
            } else {
                Block::WARPED_NYLIUM
            };
            plan.writes.push((p, soil.default_state_id));
        }
        _ => return None,
    }
    Some(())
}

async fn mushroom(plan: &mut Growth, w: &World, p: BlockPos, b: &Block) -> Option<()> {
    let soil = plan.read(w, p.down()).await?;
    let below = Block::from_state_id(soil)?;
    let nether = b.name.ends_with("_fungus");
    let (stem, cap) = match b.name {
        "crimson_fungus" if below.name == "crimson_nylium" => {
            (Block::CRIMSON_STEM, Block::NETHER_WART_BLOCK)
        }
        "warped_fungus" if below.name == "warped_nylium" => {
            (Block::WARPED_STEM, Block::WARPED_WART_BLOCK)
        }
        "red_mushroom" if get_state_by_state_id(soil)?.is_solid => {
            (Block::MUSHROOM_STEM, Block::RED_MUSHROOM_BLOCK)
        }
        "brown_mushroom" if get_state_by_state_id(soil)?.is_solid => {
            (Block::MUSHROOM_STEM, Block::BROWN_MUSHROOM_BLOCK)
        }
        _ => return None,
    };
    // The success roll consumes a valid use, even if it leaves the small plant.
    if !rand::thread_rng().gen_bool(0.4) {
        return Some(());
    }
    let height = if nether {
        rand::thread_rng().gen_range(4..=12)
    } else {
        rand::thread_rng().gen_range(4..=6)
    };
    for y in 0..height {
        let at = p.offset(Vector3::new(0, y, 0));
        if y > 0 && !plan.air(w, at).await {
            return None;
        }
        plan.writes.push((at, stem.default_state_id));
    }
    let brown = b.name == "brown_mushroom";
    let depth = if brown { 0 } else { 3 };
    for dy in 0..=depth {
        let radius: i32 = if brown {
            3
        } else if dy == 0 {
            1
        } else {
            2
        };
        for x in -radius..=radius {
            for z in -radius..=radius {
                let edge = x.abs() == radius || z.abs() == radius;
                let corner = x.abs() == radius && z.abs() == radius;
                if (dy > 0 && !edge) || (corner && (dy > 0 || brown)) {
                    continue;
                }
                let at = p.offset(Vector3::new(x, height - dy, z));
                if !plan.air(w, at).await {
                    return None;
                }
                let value = if nether {
                    if dy > 0 && rand::thread_rng().gen_ratio(1, 12) {
                        Block::SHROOMLIGHT.default_state_id
                    } else {
                        cap.default_state_id
                    }
                } else {
                    let flag = |yes| if yes { "true" } else { "false" };
                    state(
                        &cap,
                        cap.default_state_id,
                        &[
                            ("up", flag(dy == 0)),
                            ("down", "false"),
                            ("north", flag(z == -radius)),
                            ("south", flag(z == radius)),
                            ("west", flag(x == -radius)),
                            ("east", flag(x == radius)),
                        ],
                    )
                };
                plan.writes.push((at, value));
            }
        }
    }
    Some(())
}
