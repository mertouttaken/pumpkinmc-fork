use super::{
    blocks::falling::try_fall,
    fixtures::{prop, state},
    pumpkin_block::{BlockMetadata, PumpkinBlock},
    registry::BlockRegistry,
};
use crate::{
    entity::player::Player,
    world::{BlockFlags, World},
};
use pumpkin_data::block::{Block, BlockState};
use pumpkin_util::{GameMode, math::position::BlockPos};
use pumpkin_world::{
    block::{BlockDirection as D, registry::get_block},
    chunk::TickPriority,
    item::ItemStack,
};
use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
};

struct Structure(&'static str);
impl BlockMetadata for Structure {
    fn namespace(&self) -> &'static str {
        "minecraft"
    }
    fn id(&self) -> &'static str {
        self.0
    }
}
pub fn register(manager: &mut BlockRegistry) {
    for name in [
        "lightning_rod",
        "sponge",
        "wet_sponge",
        "scaffolding",
        "pointed_dripstone",
        "lectern",
        "stonecutter",
        "loom",
    ] {
        manager.register(Structure(name));
    }
}
#[async_trait::async_trait]
impl PumpkinBlock for Structure {
    async fn placed(&self, w: &Arc<World>, b: &Block, id: u16, pos: &BlockPos, _: u16, _: bool) {
        if b.name == "wet_sponge" && w.dimension_type.name().path == "the_nether" {
            w.replace_block_state(
                pos,
                id,
                Block::SPONGE.default_state_id,
                BlockFlags::NOTIFY_ALL,
            )
            .await;
        } else {
            schedule(w, b, *pos).await
        }
    }
    async fn broken(
        &self,
        b: &Block,
        p: &Player,
        pos: BlockPos,
        s: &crate::server::Server,
        _: Arc<World>,
        _: BlockState,
    ) {
        if matches!(b.name, "stonecutter" | "loom" | "lectern") {
            super::blocks::close_workstations(b, p, pos, s).await;
        }
    }
    async fn on_neighbor_update(
        &self,
        w: &Arc<World>,
        b: &Block,
        p: &BlockPos,
        _: &Block,
        _: bool,
    ) {
        schedule(w, b, *p).await;
    }
    async fn on_scheduled_tick(&self, w: &Arc<World>, b: &Block, pos: &BlockPos) {
        let Ok(id) = w.get_block_state_id(pos).await else {
            return;
        };
        if Block::from_state_id(id).is_none_or(|x| x.id != b.id) {
            return;
        }
        match b.name {
            "lightning_rod" => {
                w.replace_block_state(
                    pos,
                    id,
                    state(b, id, &[("powered", "false")]),
                    BlockFlags::NOTIFY_ALL,
                )
                .await;
            }
            "sponge" => absorb(w, *pos, id).await,
            "scaffolding" => scaffold(w, b, *pos, id).await,
            "pointed_dripstone" => spike(w, b, *pos, id).await,
            _ => {}
        }
    }
    fn has_random_tick(&self) -> bool {
        self.0 == "pointed_dripstone"
    }
    async fn random_tick(&self, b: &Block, w: &Arc<World>, p: &BlockPos) {
        if b.name == "pointed_dripstone" {
            drip(w, b, *p).await;
        }
    }
    fn can_emit_redstone_power(&self) -> bool {
        matches!(self.0, "lectern" | "lightning_rod")
    }
    async fn emits_redstone_power(&self, b: &Block, _: &BlockState, _: &D) -> bool {
        matches!(b.name, "lectern" | "lightning_rod")
    }
    async fn get_strong_redstone_power(
        &self,
        b: &Block,
        _: &World,
        _: &BlockPos,
        s: &BlockState,
        d: &D,
    ) -> u8 {
        if b.name == "lightning_rod"
            && prop(b, s.id, "powered") == "true"
            && super::fixtures::dir(&prop(b, s.id, "facing")) == *d
        {
            15
        } else {
            0
        }
    }
    async fn get_weak_redstone_power(
        &self,
        b: &Block,
        _: &World,
        _: &BlockPos,
        s: &BlockState,
        _: &D,
    ) -> u8 {
        if matches!(b.name, "lectern" | "lightning_rod") && prop(b, s.id, "powered") == "true" {
            15
        } else {
            0
        }
    }
}
async fn schedule(w: &World, b: &Block, p: BlockPos) {
    if matches!(b.name, "sponge" | "scaffolding" | "pointed_dripstone")
        && !w.is_block_tick_scheduled(&p, b).await
    {
        w.schedule_block_tick(b, p, 1, TickPriority::Normal).await;
    }
}
async fn absorb(w: &Arc<World>, pos: BlockPos, id: u16) {
    let blocks_cfg = &pumpkin_config::advanced_config().blocks;
    let max_depth = blocks_cfg.sponge_absorption_radius;
    let max_count = blocks_cfg.sponge_absorption_limit;
    let mut queue = VecDeque::from([(pos, 0u8)]);
    let mut seen = HashSet::from([pos]);
    let mut count = 0;
    while let Some((at, depth)) = queue.pop_front() {
        if depth >= max_depth {
            continue;
        }
        for d in D::all() {
            let p = at.offset(d.to_offset());
            if !seen.insert(p) {
                continue;
            }
            let Ok((b, s)) = w.get_block_and_block_state(&p).await else {
                continue;
            };
            let next = match b.name {
                "water" | "bubble_column" | "kelp" | "kelp_plant" | "seagrass"
                | "tall_seagrass" => Block::AIR.default_state_id,
                _ if prop(&b, s.id, "waterlogged") == "true" => {
                    state(&b, s.id, &[("waterlogged", "false")])
                }
                _ => continue,
            };
            if count == 0
                && !w
                    .replace_block_state(
                        &pos,
                        id,
                        Block::WET_SPONGE.default_state_id,
                        BlockFlags::NOTIFY_ALL,
                    )
                    .await
            {
                return;
            }
            if w.replace_block_state(&p, s.id, next, BlockFlags::NOTIFY_ALL)
                .await
            {
                count += 1;
                if count >= max_count {
                    return;
                }
                queue.push_back((p, depth + 1));
            }
        }
    }
}
async fn scaffold(w: &Arc<World>, b: &Block, pos: BlockPos, id: u16) {
    let Ok((below, s)) = w.get_block_and_block_state(&pos.down()).await else {
        return;
    };
    let mut distance = if below.id == b.id {
        prop(&below, s.id, "distance").parse::<u8>().unwrap_or(7)
    } else if s.is_solid {
        0
    } else {
        7
    };
    for d in D::horizontal() {
        if let Ok((other, s)) = w
            .get_block_and_block_state(&pos.offset(d.to_offset()))
            .await
            && other.id == b.id
        {
            distance = distance.min(1 + prop(&other, s.id, "distance").parse::<u8>().unwrap_or(7));
        }
    }
    if distance == 7 {
        if super::blocks::falling::can_fall_through(&below, &s) {
            try_fall(w, b, &pos).await;
        } else {
            w.break_if_unchanged(&pos, None, BlockFlags::NOTIFY_ALL, Some(id))
                .await;
        }
        return;
    }
    let next = state(
        b,
        id,
        &[
            ("distance", &distance.to_string()),
            (
                "bottom",
                if distance > 0 && below.id != b.id {
                    "true"
                } else {
                    "false"
                },
            ),
        ],
    );
    if id != next {
        w.replace_block_state(&pos, id, next, BlockFlags::NOTIFY_ALL)
            .await;
    }
}
async fn spike(w: &Arc<World>, b: &Block, pos: BlockPos, id: u16) {
    let direction = prop(b, id, "vertical_direction");
    let down = direction == "down";
    let (back, front) = if down {
        (pos.up(), pos.down())
    } else {
        (pos.down(), pos.up())
    };
    let Ok((base, s)) = w.get_block_and_block_state(&back).await else {
        return;
    };
    let chain = base.id == b.id && prop(&base, s.id, "vertical_direction") == direction;
    if !chain && (!s.is_solid || base.id == b.id) {
        if down
            && w.get_block_and_block_state(&front)
                .await
                .is_ok_and(|(a, s)| super::blocks::falling::can_fall_through(&a, &s))
        {
            try_fall(w, b, &pos).await;
        } else if down && w.get_block(&front).await.is_ok_and(|v| v.id == b.id) {
            // Detach the unsupported column from the bottom so the tip falls first.
            let mut end = pos;
            for _ in 0..384 {
                if w.get_block_and_block_state(&end.down())
                    .await
                    .is_ok_and(|(a, t)| {
                        a.id == b.id && prop(&a, t.id, "vertical_direction") == "down"
                    })
                {
                    end = end.down()
                } else {
                    break;
                }
            }
            if w.get_block_and_block_state(&end.down())
                .await
                .is_ok_and(|(a, t)| super::blocks::falling::can_fall_through(&a, &t))
            {
                try_fall(w, b, &end).await;
            } else if let Ok(t) = w.get_block_state_id(&end).await
                && Block::from_state_id(t).is_some_and(|a| a.id == b.id)
            {
                w.break_if_unchanged(&end, None, BlockFlags::NOTIFY_ALL, Some(t))
                    .await;
            }
            schedule(w, b, pos).await;
        } else {
            w.break_if_unchanged(&pos, None, BlockFlags::NOTIFY_ALL, Some(id))
                .await;
        }
        return;
    }
    let thickness = if let Ok((other, t)) = w.get_block_and_block_state(&front).await
        && other.id == b.id
    {
        if prop(&other, t.id, "vertical_direction") != direction {
            "tip_merge"
        } else if prop(&other, t.id, "thickness").starts_with("tip") {
            "frustum"
        } else if chain {
            "middle"
        } else {
            "base"
        }
    } else {
        "tip"
    };
    let next = state(b, id, &[("thickness", thickness)]);
    if next != id {
        w.replace_block_state(&pos, id, next, BlockFlags::NOTIFY_ALL)
            .await;
    }
}
async fn drip(w: &Arc<World>, b: &Block, pos: BlockPos) {
    let Ok(id) = w.get_block_state_id(&pos).await else {
        return;
    };
    if Block::from_state_id(id).is_none_or(|x| x.id != b.id)
        || prop(b, id, "vertical_direction") != "down"
        || prop(b, id, "thickness") != "tip"
        // A submerged tip cannot drip or propagate its waterlogged state into air.
        || prop(b, id, "waterlogged") == "true"
    {
        return;
    }
    let mut base = pos.up();
    for _ in 0..10 {
        let Ok((segment, state)) = w.get_block_and_block_state(&base).await else {
            return;
        };
        if segment.id != b.id {
            break;
        }
        if prop(b, state.id, "vertical_direction") != "down" {
            return;
        }
        base = base.up();
    }
    let Ok(fluid) = w.get_block_state_id(&base.up()).await else {
        return;
    };
    let water = fluid == Block::WATER.default_state_id;
    if !water && fluid != Block::LAVA.default_state_id {
        return;
    }
    let grow = water
        && rand::random::<f32>() < 0.01138
        && w.get_block(&base)
            .await
            .is_ok_and(|a| a.name == "dripstone_block");
    let mut p = pos.down();
    if grow && rand::random::<bool>() {
        w.replace_block_state(&p, Block::AIR.default_state_id, id, BlockFlags::NOTIFY_ALL)
            .await;
        return;
    }
    for _ in 0..11 {
        let Ok((target, s)) = w.get_block_and_block_state(&p).await else {
            return;
        };
        if s.air {
            p = p.down();
            continue;
        }
        if matches!(target.name, "cauldron" | "water_cauldron") {
            if rand::random::<f32>() >= if water { 0.17578 } else { 0.05859 } {
                return;
            }
            let next = if water {
                let n = prop(&target, s.id, "level").parse::<u8>().unwrap_or(0);
                state(
                    &Block::WATER_CAULDRON,
                    Block::WATER_CAULDRON.default_state_id,
                    &[("level", &(n + 1).min(3).to_string())],
                )
            } else if target.name == "cauldron" {
                Block::LAVA_CAULDRON.default_state_id
            } else {
                return;
            };
            w.replace_block_state(&p, s.id, next, BlockFlags::NOTIFY_ALL)
                .await;
        } else if grow && s.is_solid && p.up() != pos {
            w.replace_block_state(
                &p.up(),
                Block::AIR.default_state_id,
                state(b, id, &[("vertical_direction", "up")]),
                BlockFlags::NOTIFY_ALL,
            )
            .await;
        }
        break;
    }
}

const STAGES: [&str; 4] = ["", "exposed_", "weathered_", "oxidized_"];
fn copper(name: &str) -> Option<(&str, usize, bool)> {
    let bare = name.strip_prefix("waxed_").unwrap_or(name);
    let (age, kind) = STAGES
        .iter()
        .enumerate()
        .skip(1)
        .find_map(|(i, s)| bare.strip_prefix(s).map(|k| (i, k)))
        .unwrap_or((0, bare));
    let kind = match kind {
        "copper_block" | "copper" => "copper",
        "cut_copper" | "cut_copper_stairs" | "cut_copper_slab" | "chiseled_copper"
        | "copper_grate" | "copper_bulb" | "copper_door" | "copper_trapdoor" => kind,
        _ => return None,
    };
    Some((kind, age, bare != name))
}
async fn transform(
    w: &Arc<World>,
    pos: BlockPos,
    b: &Block,
    kind: &str,
    age: usize,
    wax: bool,
) -> bool {
    let suffix = if age == 0 && kind == "copper" {
        "copper_block"
    } else {
        kind
    };
    let Some(next) = get_block(&format!(
        "{}{}{}",
        if wax { "waxed_" } else { "" },
        STAGES[age],
        suffix
    )) else {
        return false;
    };
    let Ok((current, s)) = w.get_block_and_block_state(&pos).await else {
        return false;
    };
    if current.id != b.id {
        return false;
    }
    let convert = |id| {
        b.properties(id)
            .and_then(|p| next.from_properties(p.to_props()))
            .map_or(next.default_state_id, |p| p.to_state_id(&next))
    };
    if kind == "copper_door" {
        let other = if prop(b, s.id, "half") == "upper" {
            pos.down()
        } else {
            pos.up()
        };
        let Ok((o, t)) = w.get_block_and_block_state(&other).await else {
            return false;
        };
        if o.id != b.id || prop(b, t.id, "half") == prop(b, s.id, "half") {
            return false;
        }
        if !w
            .replace_block_state(&other, t.id, convert(t.id), BlockFlags::NOTIFY_LISTENERS)
            .await
        {
            return false;
        }
        if !w
            .replace_block_state(&pos, s.id, convert(s.id), BlockFlags::NOTIFY_ALL)
            .await
        {
            w.replace_block_state(&other, convert(t.id), t.id, BlockFlags::NOTIFY_ALL)
                .await;
            return false;
        }
        return true;
    }
    w.replace_block_state(&pos, s.id, convert(s.id), BlockFlags::NOTIFY_ALL)
        .await
}
pub(super) async fn copper_use(
    player: &Player,
    w: &Arc<World>,
    b: &Block,
    pos: BlockPos,
    stack: &ItemStack,
    slot: usize,
) -> bool {
    let Some((kind, age, wax)) = copper(b.name) else {
        return false;
    };
    let item = stack.item.registry_key;
    if item == "honeycomb" && !wax {
        if !player.consume_one(slot, stack, None).await {
            return true;
        }
        if transform(w, pos, b, kind, age, true).await {
            player.grant_action("minecraft:husbandry/wax_on").await;
        } else if player.gamemode.load() != GameMode::Creative {
            let mut refund = stack.clone();
            refund.item_count = 1;
            player.return_stack(refund).await;
        }
    } else if item.ends_with("_axe") && (wax || age > 0) {
        if transform(w, pos, b, kind, if wax { age } else { age - 1 }, false).await {
            if wax {
                player.grant_action("minecraft:husbandry/wax_off").await;
            }
            player.wear(slot, stack).await;
        }
    } else {
        return false;
    }
    true
}
pub(crate) async fn oxidize(w: &Arc<World>, b: &Block, pos: BlockPos) {
    if !pumpkin_config::advanced_config()
        .blocks
        .copper_oxidation_enabled
    {
        return;
    }
    let Some((kind, age, false)) = copper(b.name) else {
        return;
    };
    if age == 3 || rand::random::<f32>() >= 0.05688889 {
        return;
    }
    let mut older = 1f32;
    let mut total = 1f32;
    for x in -4i32..=4 {
        for y in -4i32..=4 {
            for z in -4i32..=4 {
                if !(1..=4).contains(&(x.abs() + y.abs() + z.abs())) {
                    continue;
                }
                if let Some(other) =
                    crate::entity::ai::path::loaded_state(w, BlockPos(pos.0.add_raw(x, y, z)))
                        .await
                        .and_then(Block::from_state_id)
                    && let Some((_, a, false)) = copper(other.name)
                {
                    if a < age {
                        return;
                    }
                    total += 1.;
                    if a > age {
                        older += 1.;
                    }
                }
            }
        }
    }
    if rand::random::<f32>() < (older / total).powi(2) * if age == 0 { 0.75 } else { 1. } {
        transform(w, pos, b, kind, age + 1, false).await;
    }
}
pub(crate) async fn clean_copper(w: &Arc<World>, pos: BlockPos, rod_support: Option<BlockPos>) {
    // A rod directs the strike only into its support, even if that support is not copper.
    let candidates = [pos, pos.down(), pos.down().down()];
    let targets = match &rod_support {
        Some(support) => std::slice::from_ref(support),
        None => candidates.as_slice(),
    };
    for &at in targets {
        if let Ok(b) = w.get_block(&at).await
            && let Some((kind, _, false)) = copper(b.name)
        {
            transform(w, at, &b, kind, 0, false).await;
            for _ in 0..3 {
                let mut p = at;
                for _ in 0..5 {
                    let delta = || i32::from(rand::random::<u8>() % 3) - 1;
                    let n = BlockPos(p.0.add_raw(delta(), delta(), delta()));
                    if let Ok(other) = w.get_block(&n).await
                        && let Some((k, age, false)) = copper(other.name)
                    {
                        if age > 0 {
                            transform(w, n, &other, k, age - 1, false).await;
                        }
                        p = n;
                    }
                }
            }
            break;
        }
    }
}
