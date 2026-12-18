use std::sync::Arc;

use crate::block::pumpkin_block::BlockMetadata;
use async_trait::async_trait;
use pumpkin_data::block::{Block, BlockProperties, Boolean, HorizontalFacing};
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_protocol::server::play::SUseItemOn;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::block::FacingExt;
use pumpkin_world::block::{BlockDirection, HorizontalFacingExt};
use pumpkin_world::chunk::TickPriority;

use crate::{
    block::pumpkin_block::PumpkinBlock,
    server::Server,
    world::{BlockFlags, World},
};

use super::get_redstone_power;

type PistonProps = pumpkin_data::block::StickyPistonLikeProperties;

pub struct PistonBlock(pub &'static str);
impl BlockMetadata for PistonBlock {
    fn namespace(&self) -> &'static str {
        "minecraft"
    }
    fn id(&self) -> &'static str {
        self.0
    }
}

fn breaks_on_push(block: &Block) -> bool {
    let n = block.name;
    matches!(
        n,
        "sugar_cane"
            | "bamboo"
            | "cactus"
            | "melon"
            | "pumpkin"
            | "carved_pumpkin"
            | "jack_o_lantern"
            | "torch"
            | "wall_torch"
            | "soul_torch"
            | "soul_wall_torch"
            | "redstone_torch"
            | "redstone_wall_torch"
            | "redstone_wire"
            | "repeater"
            | "comparator"
            | "lever"
            | "tripwire_hook"
            | "cobweb"
            | "flower_pot"
            | "short_grass"
            | "tall_grass"
            | "fern"
            | "large_fern"
            | "poppy"
            | "dandelion"
            | "wheat"
            | "carrots"
            | "potatoes"
            | "beetroots"
            | "snow"
            | "kelp"
            | "kelp_plant"
    ) || n.ends_with("_button")
        || n.ends_with("_pressure_plate")
        || n.ends_with("_sapling")
        || n.ends_with("_bed")
        || n.ends_with("_door")
        || n.ends_with("_carpet")
        || n.ends_with("_banner")
}

fn movable(block: &Block, state: &pumpkin_data::block::BlockState) -> bool {
    if state.air || state.hardness < 0.0 || state.block_entity_type.is_some() {
        return false;
    }
    if matches!(block.name, "piston" | "sticky_piston") {
        // Unextended pistons are movable when slime/honey piston structures are enabled.
        return pumpkin_config::advanced_config()
            .redstone
            .slime_honey_pistons
            && !PistonProps::from_state_id(state.id, block)
                .extended
                .to_bool();
    }
    !matches!(
        block.name,
        "obsidian"
            | "crying_obsidian"
            | "respawn_anchor"
            | "reinforced_deepslate"
            | "piston_head"
            | "moving_piston"
            | "water"
            | "lava"
            | "nether_portal"
            | "end_portal"
            | "end_portal_frame"
            | "budding_amethyst"
    )
}

fn head_state(dir: BlockDirection, sticky: bool) -> u16 {
    let head = Block::PISTON_HEAD;
    let mut props = head.properties(head.default_state_id).unwrap().to_props();
    for (key, value) in &mut props {
        match key.as_str() {
            "facing" => *value = format!("{dir:?}").to_lowercase(),
            "type" => *value = if sticky { "sticky" } else { "normal" }.into(),
            _ => {}
        }
    }
    head.from_properties(props).unwrap().to_state_id(&head)
}

const MOVE: BlockFlags = BlockFlags::NOTIFY_LISTENERS
    .union(BlockFlags::FORCE_STATE)
    .union(BlockFlags::SKIP_BLOCK_ADDED_CALLBACK);

struct PistonPlan {
    changes: Vec<(BlockPos, u16)>,
    to_break: Vec<BlockPos>,
}

// Resolve the complete moving group before modifying any blocks. A solid
// obstruction on any branch cancels the entire extension/retraction.
async fn movement(
    w: &World,
    base: BlockPos,
    first: BlockPos,
    travel: BlockDirection,
    pull: bool,
) -> Option<PistonPlan> {
    let push_limit = pumpkin_config::advanced_config()
        .performance
        .piston_push_limit;
    let head = first.offset(travel.to_offset());
    let mut todo = Vec::with_capacity(push_limit.min(32));
    todo.push((first, !pull, None));
    let mut group: Vec<(BlockPos, u16)> = Vec::with_capacity(push_limit.min(32));
    let mut seen: Vec<BlockPos> = Vec::with_capacity(push_limit.min(32));
    let mut to_break: Vec<BlockPos> = Vec::new();

    while let Some((pos, required, adhesive)) = todo.pop() {
        if pull && pos == head {
            continue;
        }
        if pos == base {
            if required {
                return None;
            }
            continue;
        }
        if seen.contains(&pos) {
            continue;
        }
        let (b, s) = w.get_block_and_block_state(&pos).await.ok()?;
        if s.air || (s.replaceable && !breaks_on_push(&b)) {
            continue;
        }
        // Slime and honey blocks do not stick to each other.
        if matches!(
            (adhesive, b.name),
            (Some("slime_block"), "honey_block") | (Some("honey_block"), "slime_block")
        ) {
            continue;
        }
        // Glazed terracotta can be pushed directly, but never sticks to slime/honey or pulls.
        if (adhesive.is_some() || pull && pos == first) && b.name.ends_with("glazed_terracotta") {
            continue;
        }
        if breaks_on_push(&b) {
            // Fragile blocks break when pushed into, and are ignored when pulled/dragged by slime/honey.
            if adhesive.is_none() && !(pull && pos == first) && !to_break.contains(&pos) {
                to_break.push(pos);
            }
            continue;
        }
        if !movable(&b, &s) {
            if required {
                return None;
            }
            continue;
        }
        if seen.len() >= push_limit {
            return None;
        }
        seen.push(pos);
        group.push((pos, s.id));
        todo.push((pos.offset(travel.to_offset()), true, None));
        if pumpkin_config::advanced_config()
            .redstone
            .slime_honey_pistons
            && matches!(b.name, "slime_block" | "honey_block")
        {
            for side in BlockDirection::all() {
                if side != travel {
                    todo.push((pos.offset(side.to_offset()), false, Some(b.name)));
                }
            }
        }
    }
    let mut changes = Vec::with_capacity(group.len() * 2);
    for &(p, _) in &group {
        if !seen.contains(&p.offset(travel.opposite().to_offset())) {
            changes.push((p, Block::AIR.default_state_id));
        }
    }
    for (p, id) in group {
        changes.push((p.offset(travel.to_offset()), id));
    }
    Some(PistonPlan { changes, to_break })
}

async fn update(world: &Arc<World>, block: &Block, pos: &BlockPos) {
    let Ok((base, state)) = world.get_block_and_block_state(pos).await else {
        return;
    };
    if base.id != block.id {
        return;
    }
    let mut props = PistonProps::from_state_id(state.id, block);
    let dir = props.facing.to_block_direction();
    let sticky = block.id == Block::STICKY_PISTON.id;
    let mut powered = false;
    for side in BlockDirection::all() {
        if side == dir {
            continue;
        }
        let neighbor = pos.offset(side.to_offset());
        if let Ok((b, s)) = world.get_block_and_block_state(&neighbor).await
            && get_redstone_power(&b, &s, world, neighbor, &side).await > 0
        {
            powered = true;
            break;
        }
    }
    // Java Edition quasi-connectivity: pistons also detect power at pos.up().
    if !powered
        && pumpkin_config::advanced_config()
            .redstone
            .piston_quasi_connectivity
        && super::block_receives_redstone_power(world, &pos.up()).await
    {
        powered = true;
    }
    if props.extended.to_bool() == powered {
        return;
    }
    let front = pos.offset(dir.to_offset());
    let mut changes = Vec::new();
    let mut to_break = Vec::new();
    if powered {
        let Some(plan) = movement(world, *pos, front, dir, false).await else {
            return;
        };
        changes.extend(plan.changes);
        to_break.extend(plan.to_break);
        changes.push((front, head_state(dir, sticky)));
    } else if world
        .get_block(&front)
        .await
        .is_ok_and(|b| b.id == Block::PISTON_HEAD.id)
    {
        changes.push((front, Block::AIR.default_state_id));
        if sticky
            && let Some(plan) = movement(
                world,
                *pos,
                front.offset(dir.to_offset()),
                dir.opposite(),
                true,
            )
            .await
        {
            changes.extend(plan.changes);
            to_break.extend(plan.to_break);
        }
    }
    for break_pos in to_break {
        let Ok((fragile, snapshot)) = world.get_block_and_block_state(&break_pos).await else {
            return;
        };
        if !breaks_on_push(&fragile)
            || !world
                .break_if_unchanged(&break_pos, None, MOVE, Some(snapshot.id))
                .await
        {
            return;
        }
    }
    props.extended = Boolean::from_bool(powered);
    // Notify neighbors after the entire plan, so breaking a crop cannot re-enter this piston.
    if !world
        .replace_block_state(pos, state.id, props.to_state_id(block), MOVE)
        .await
    {
        return;
    }
    for (at, id) in &changes {
        world.set_block_state(at, *id, MOVE).await;
    }
    world
        .play_block_sound(
            if powered {
                Sound::BlockPistonExtend
            } else {
                Sound::BlockPistonContract
            },
            SoundCategory::Blocks,
            *pos,
        )
        .await;
    for (at, _) in changes {
        world.update_neighbors(&at, None).await;
    }
}

fn auto_piston_allows(
    cfg: &pumpkin_config::AutoPistonConfig,
    world: &World,
    block: &Block,
) -> bool {
    cfg.is_world_enabled(&world.level.level_info.level_name)
        && (block.id == Block::PISTON.id
            || (cfg.include_sticky_piston && block.id == Block::STICKY_PISTON.id))
}

pub(crate) fn auto_faces(world: &World, block: &Block, id: u16, dir: BlockDirection) -> bool {
    if !auto_piston_allows(&pumpkin_config::advanced_config().auto_piston, world, block) {
        return false;
    }
    let props = PistonProps::from_state_id(id, block);
    !props.extended.to_bool() && props.facing.to_block_direction() == dir
}

fn harvestable(block: &Block, state_id: u16) -> bool {
    use crate::block::fixtures::prop;
    let cfg = &pumpkin_config::advanced_config().auto_piston;
    if !cfg.matches_crop(block.name) {
        return false;
    }
    let age = match block.name {
        "wheat" | "potatoes" | "carrots" => 7,
        "beetroots" | "sweet_berry_bush" | "nether_wart" => 3,
        "cocoa" => 2,
        _ => return true,
    };
    prop(block, state_id, "age")
        .parse::<u8>()
        .is_ok_and(|a| a >= age)
}

async fn schedule_auto_harvest(world: &World, block: &Block, pos: &BlockPos) {
    let cfg = &pumpkin_config::advanced_config().auto_piston;
    if !auto_piston_allows(cfg, world, block) {
        return;
    }
    let Ok((base, state)) = world.get_block_and_block_state(pos).await else {
        return;
    };
    if base.id != block.id {
        return;
    }
    let props = PistonProps::from_state_id(state.id, block);
    let front = pos.offset(props.facing.to_block_direction().to_offset());
    let ready = !props.extended.to_bool()
        && world
            .get_block_and_block_state(&front)
            .await
            .is_ok_and(|(b, s)| harvestable(&b, s.id));
    world
        .level
        .set_unique_block_tick(
            block.id,
            *pos,
            ready.then_some(cfg.delay_ticks.max(1)),
            TickPriority::Normal,
        )
        .await;
}

#[async_trait]
impl PumpkinBlock for PistonBlock {
    async fn on_place(
        &self,
        _server: &Server,
        _world: &World,
        block: &Block,
        _face: &BlockDirection,
        _pos: &BlockPos,
        _use_item_on: &SUseItemOn,
        player_direction: &HorizontalFacing,
        _other: bool,
    ) -> u16 {
        let mut props = PistonProps::default(block);
        props.extended = Boolean::from_bool(false);
        props.facing = player_direction.to_block_direction().opposite().to_facing();
        props.to_state_id(block)
    }
    async fn placed(
        &self,
        world: &Arc<World>,
        block: &Block,
        _id: u16,
        pos: &BlockPos,
        _old: u16,
        _notify: bool,
    ) {
        update(world, block, pos).await;
        schedule_auto_harvest(world, block, pos).await;
    }
    async fn on_neighbor_update(
        &self,
        world: &Arc<World>,
        block: &Block,
        pos: &BlockPos,
        _source: &Block,
        _notify: bool,
    ) {
        update(world, block, pos).await;
        schedule_auto_harvest(world, block, pos).await;
    }
    // Growth often updates listeners without notifying redstone neighbors.
    async fn get_state_for_neighbor_update(
        &self,
        world: &World,
        block: &Block,
        state: u16,
        pos: &BlockPos,
        direction: &BlockDirection,
        _neighbor_pos: &BlockPos,
        _neighbor_state: u16,
    ) -> u16 {
        if auto_faces(world, block, state, *direction) {
            schedule_auto_harvest(world, block, pos).await;
        }
        state
    }

    async fn random_tick(&self, block: &Block, world: &Arc<World>, pos: &BlockPos) {
        // Recover farms loaded without a pending tick (e.g. after enabling the feature).
        schedule_auto_harvest(world, block, pos).await;
    }

    async fn on_scheduled_tick(&self, world: &Arc<World>, block: &Block, pos: &BlockPos) {
        let cfg = &pumpkin_config::advanced_config().auto_piston;
        if !auto_piston_allows(cfg, world, block) {
            return;
        }
        let Ok((base, state)) = world.get_block_and_block_state(pos).await else {
            return;
        };
        if base.id != block.id {
            return;
        }
        let props = PistonProps::from_state_id(state.id, block);
        if props.extended.to_bool() {
            return;
        }
        let front = pos.offset(props.facing.to_block_direction().to_offset());
        if let Ok((crop, snapshot)) = world.get_block_and_block_state(&front).await
            && harvestable(&crop, snapshot.id)
            && world
                .get_block_state_id(pos)
                .await
                .is_ok_and(|id| id == state.id)
            && world
                .break_if_unchanged(&front, None, BlockFlags::NOTIFY_ALL, Some(snapshot.id))
                .await
        {
            world
                .play_block_sound(Sound::BlockPistonExtend, SoundCategory::Blocks, *pos)
                .await;
        }
    }
    async fn on_state_replaced(
        &self,
        world: &Arc<World>,
        block: &Block,
        pos: BlockPos,
        old: u16,
        _moved: bool,
    ) {
        world
            .level
            .set_unique_block_tick(block.id, pos, None, TickPriority::Normal)
            .await;
        let props = PistonProps::from_state_id(old, block);
        if props.extended.to_bool() {
            let front = pos.offset(props.facing.to_block_direction().to_offset());
            if world
                .get_block(&front)
                .await
                .is_ok_and(|b| b.id == Block::PISTON_HEAD.id)
            {
                world
                    .set_block_state(&front, Block::AIR.default_state_id, MOVE)
                    .await;
            }
        }
    }
}
