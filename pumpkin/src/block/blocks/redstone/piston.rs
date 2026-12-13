use std::sync::Arc;

use crate::block::pumpkin_block::BlockMetadata;
use async_trait::async_trait;
use pumpkin_data::block::{Block, BlockProperties, Boolean, HorizontalFacing};
use pumpkin_protocol::server::play::SUseItemOn;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::block::FacingExt;
use pumpkin_world::block::{BlockDirection, HorizontalFacingExt};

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

fn movable(block: &Block, state: &pumpkin_data::block::BlockState) -> bool {
    !state.air
        && state.hardness >= 0.0
        && state.block_entity_type.is_none()
        && !matches!(
            block.name,
            "obsidian"
                | "crying_obsidian"
                | "respawn_anchor"
                | "reinforced_deepslate"
                | "piston_head"
                | "moving_piston"
                | "piston"
                | "sticky_piston"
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
    if props.extended.to_bool() == powered {
        return;
    }
    let front = pos.offset(dir.to_offset());
    let mut changes = Vec::new();
    if powered {
        let mut next = front;
        let mut line = Vec::new();
        loop {
            let Ok((b, s)) = world.get_block_and_block_state(&next).await else {
                return;
            };
            if s.air || s.replaceable {
                break;
            }
            if line.len() == 12 || !movable(&b, &s) {
                return;
            }
            next = next.offset(dir.to_offset());
            line.push((next, s.id));
        }
        changes.extend(line.into_iter().rev());
        changes.push((front, head_state(dir, sticky)));
    } else if world
        .get_block(&front)
        .await
        .is_ok_and(|b| b.id == Block::PISTON_HEAD.id)
    {
        let beyond = front.offset(dir.to_offset());
        let mut replacement = Block::AIR.default_state_id;
        if sticky
            && let Ok((b, s)) = world.get_block_and_block_state(&beyond).await
            && movable(&b, &s)
        {
            replacement = s.id;
            changes.push((beyond, Block::AIR.default_state_id));
        }
        changes.push((front, replacement));
    }
    props.extended = Boolean::from_bool(powered);
    world
        .set_block_state(pos, props.to_state_id(block), MOVE)
        .await;
    for (at, id) in &changes {
        world.set_block_state(at, *id, MOVE).await;
    }
    for (at, _) in changes {
        world.update_neighbors(&at, None).await;
    }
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
    }
    async fn on_state_replaced(
        &self,
        world: &Arc<World>,
        block: &Block,
        pos: BlockPos,
        old: u16,
        _moved: bool,
    ) {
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
