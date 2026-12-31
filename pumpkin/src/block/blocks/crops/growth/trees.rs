use super::*;
use pumpkin_data::tag::Tagable;
use std::collections::{HashSet, VecDeque};

async fn square(plan: &mut Growth, w: &World, p: BlockPos, b: &Block) -> Option<BlockPos> {
    'corner: for (dx, dz) in [(0, 0), (-1, 0), (0, -1), (-1, -1)] {
        let base = p.offset(Vector3::new(dx, 0, dz));
        for x in 0..2 {
            for z in 0..2 {
                let at = base.offset(Vector3::new(x, 0, z));
                if !plan
                    .read(w, at)
                    .await
                    .and_then(Block::from_state_id)
                    .is_some_and(|other| other.id == b.id)
                {
                    continue 'corner;
                }
            }
        }
        return Some(base);
    }
    None
}

struct Shape {
    logs: HashSet<BlockPos>,
    leaves: HashSet<BlockPos>,
}
impl Shape {
    fn layer(&mut self, at: BlockPos, width: i32, r: i32) {
        for x in -r..width + r {
            for z in -r..width + r {
                let dx = x - x.clamp(0, width - 1);
                let dz = z - z.clamp(0, width - 1);
                if dx * dx + dz * dz <= r * r + r / 2 {
                    self.leaves.insert(at.offset(Vector3::new(x, 0, z)));
                }
            }
        }
    }
    fn grow(base: BlockPos, wood: &str, width: i32) -> Self {
        let mut rng = rand::thread_rng();
        let mut shape = Self {
            logs: HashSet::new(),
            leaves: HashSet::new(),
        };
        let height = match (wood, width) {
            ("spruce", 2) => rng.gen_range(14..=22),
            ("jungle", 2) => rng.gen_range(12..=24),
            ("spruce", _) => rng.gen_range(6..=10),
            ("jungle", _) => rng.gen_range(5..=10),
            ("oak", _) if rng.gen_ratio(1, 10) => rng.gen_range(8..=11),
            ("birch", _) => rng.gen_range(5..=7),
            ("dark_oak" | "pale_oak", _) => rng.gen_range(6..=9),
            ("cherry" | "acacia" | "mangrove", _) => rng.gen_range(5..=8),
            _ => rng.gen_range(4..=6),
        };
        for x in 0..width {
            for z in 0..width {
                for y in 0..height {
                    shape.logs.insert(base.offset(Vector3::new(x, y, z)));
                }
            }
        }
        let top = base.offset(Vector3::new(0, height - 1, 0));
        match wood {
            "spruce" => {
                shape.layer(top.up(), width, 0);
                for depth in 0..height * 2 / 3 {
                    let radius =
                        (1 + depth / 3).min(width + 1) - i32::from(depth % 3 == 2 && depth > 2);
                    shape.layer(top.offset(Vector3::new(0, -depth, 0)), width, radius);
                }
            }
            "acacia" | "cherry" | "azalea" | "mangrove" => {
                let (dx, dz) = [(1, 0), (0, 1), (-1, 0), (0, -1)][rng.gen_range(0..4)];
                for side in [-1, 1] {
                    let mut tip = top.offset(Vector3::new(0, if side < 0 { -2 } else { -1 }, 0));
                    for _ in 0..rng.gen_range(1..=2) {
                        tip = tip.offset(Vector3::new(dx * side, 0, dz * side));
                        shape.logs.insert(tip);
                    }
                    tip = tip.up();
                    shape.logs.insert(tip);
                    shape.layer(tip, width, 2);
                    shape.layer(tip.up(), width, if wood == "acacia" { 1 } else { 2 });
                    if wood != "acacia" {
                        shape.layer(tip.down(), width, 2);
                        shape.layer(tip.up().up(), width, 1);
                    }
                }
            }
            _ => {
                if wood == "oak" && height >= 8 {
                    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        let fork = top.offset(Vector3::new(0, -rng.gen_range(2..=4), 0));
                        shape.logs.insert(fork.offset(Vector3::new(dx, 0, dz)));
                        let tip = fork.offset(Vector3::new(2 * dx, 1, 2 * dz));
                        shape.logs.insert(tip.down());
                        shape.logs.insert(tip);
                        shape.layer(tip, 1, 2);
                        shape.layer(tip.up(), 1, 1);
                    }
                }
                let radius = if width == 2 { 3 } else { 2 };
                for (dy, r) in [(-2, radius - 1), (-1, radius), (0, radius), (1, radius - 1)] {
                    shape.layer(top.offset(Vector3::new(0, dy, 0)), width, r);
                }
                if width == 2 {
                    for (i, (x, z, dx, dz)) in
                        [(0, 0, -1, 0), (1, 1, 1, 0), (0, 0, 0, -1), (1, 1, 0, 1)]
                            .into_iter()
                            .enumerate()
                    {
                        let depth = if wood == "jungle" {
                            3 + i as i32 * 2
                        } else {
                            2
                        };
                        let mut tip = top.offset(Vector3::new(x, -depth, z));
                        for _ in 0..2 {
                            tip = tip.offset(Vector3::new(dx, 0, dz));
                            shape.logs.insert(tip);
                        }
                        shape.layer(tip, 1, 2);
                        shape.layer(tip.up(), 1, 1);
                    }
                }
            }
        }
        shape
    }
}

pub(in crate::block::blocks::crops) async fn tree(
    world: &World,
    b: &Block,
    p: BlockPos,
    id: u16,
) -> Option<Growth> {
    let wood = match b.name {
        "azalea" | "flowering_azalea" => "azalea",
        "mangrove_propagule" if prop(b, id, "hanging") != "true" => "mangrove",
        n => n.strip_suffix("_sapling")?,
    };
    let log = if wood == "azalea" {
        Block::OAK_LOG
    } else {
        Block::from_registry_key(&format!("{wood}_log"))?
    };
    let leaves = Block::from_registry_key(&format!("{wood}_leaves"))?;
    let mut plan = Growth::new(p, id);
    let square = if matches!(wood, "dark_oak" | "pale_oak" | "jungle" | "spruce") {
        square(&mut plan, world, p, b).await
    } else {
        None
    };
    if matches!(wood, "dark_oak" | "pale_oak") && square.is_none() {
        return None;
    }
    let width = if square.is_some() { 2 } else { 1 };
    let base = square.unwrap_or(p);
    for x in 0..width {
        for z in 0..width {
            let at = base.offset(Vector3::new(x, 0, z));
            let soil = Block::from_state_id(plan.read(world, at.down()).await?)?;
            if wood == "azalea" {
                if soil.is_tagged_with("minecraft:azalea_grows_on") != Some(true) {
                    return None;
                }
                plan.writes
                    .push((at.down(), Block::ROOTED_DIRT.default_state_id));
            } else if !can_crop_survive(world, b.name, &at).await {
                return None;
            } else if matches!(soil.name, "grass_block" | "farmland" | "mycelium") {
                plan.writes.push((at.down(), Block::DIRT.default_state_id));
            }
        }
    }
    // Convert exposed soil around giant spruces without replacing the four root cells twice.
    if wood == "spruce" && width == 2 {
        for x in -2i32..=3 {
            for z in -2i32..=3 {
                let dx = x - x.clamp(0, 1);
                let dz = z - z.clamp(0, 1);
                if !(1..=5).contains(&(dx * dx + dz * dz)) {
                    continue;
                }
                let at = base.offset(Vector3::new(x, 0, z));
                if plan.air(world, at).await
                    && plan
                        .read(world, at.down())
                        .await
                        .and_then(Block::from_state_id)
                        .is_some_and(|soil| matches!(soil.name, "dirt" | "grass_block"))
                {
                    plan.writes
                        .push((at.down(), Block::PODZOL.default_state_id));
                }
            }
        }
    }
    if wood == "mangrove" {
        for (x, z) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let at = base.offset(Vector3::new(x, 0, z));
            if plan
                .read(world, at.down())
                .await
                .and_then(get_state_by_state_id)
                .is_some_and(|s| s.is_solid)
                && let Some(old) = plan.read(world, at).await
                && (old == Block::WATER.default_state_id || get_state_by_state_id(old)?.air)
            {
                let root = Block::MANGROVE_ROOTS;
                let wet = if old == Block::WATER.default_state_id {
                    "true"
                } else {
                    "false"
                };
                plan.writes.push((
                    at,
                    state(&root, root.default_state_id, &[("waterlogged", wet)]),
                ));
            }
        }
    }
    let Shape {
        logs,
        leaves: mut canopy,
    } = Shape::grow(base, wood, width);
    let mut queue = VecDeque::new();
    for &at in &logs {
        let old = plan.read(world, at).await?;
        let block = Block::from_state_id(old)?;
        if at.0.y == base.0.y {
            if block.id != b.id {
                return None;
            }
        } else if !get_state_by_state_id(old)?.air
            && (!block.name.ends_with("_leaves")
                || prop(&block, old, "persistent") == "true"
                || prop(&block, old, "waterlogged") == "true")
        {
            return None;
        }
        let axis = if at.0.x < base.0.x || at.0.x >= base.0.x + width {
            "x"
        } else if at.0.z < base.0.z || at.0.z >= base.0.z + width {
            "z"
        } else {
            "y"
        };
        plan.writes.push((
            at,
            if axis == "y" {
                log.default_state_id
            } else {
                state(&log, log.default_state_id, &[("axis", axis)])
            },
        ));
        queue.push_back((at, 0u8));
        canopy.remove(&at);
    }
    // Traverse actual connected leaves. Obstacles must not shorten decay distances.
    let mut placed = 0;
    while let Some((at, dist)) = queue.pop_front() {
        if dist >= 6 {
            continue;
        }
        for (x, y, z) in [
            (1, 0, 0),
            (-1, 0, 0),
            (0, 1, 0),
            (0, -1, 0),
            (0, 0, 1),
            (0, 0, -1),
        ] {
            let next = at.offset(Vector3::new(x, y, z));
            if !canopy.remove(&next) {
                continue;
            }
            let old = plan.read(world, next).await?;
            if !get_state_by_state_id(old)?.air {
                if Block::from_state_id(old)?.name.ends_with("_leaves") {
                    queue.push_back((next, dist + 1));
                } else if logs.contains(&next.down()) {
                    return None;
                }
                continue;
            }
            let leaf = if wood == "azalea" && rand::thread_rng().gen_ratio(1, 4) {
                &Block::FLOWERING_AZALEA_LEAVES
            } else {
                &leaves
            };
            let value = state(
                leaf,
                leaf.default_state_id,
                &[("distance", &(dist + 1).to_string())],
            );
            plan.writes.push((next, value));
            placed += 1;
            queue.push_back((next, dist + 1));
        }
    }
    (placed > 0).then_some(plan)
}
