use std::sync::Arc;

use async_trait::async_trait;
use pumpkin_data::{
    block::{Block, BlockState},
    sound::{Sound, SoundCategory},
};
use pumpkin_macros::pumpkin_block;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::{block::BlockDirection, chunk::TickPriority};

use crate::{
    block::{
        fixtures::{dir as parse_dir, prop, state},
        pumpkin_block::PumpkinBlock,
    },
    world::{BlockFlags, World},
};

#[pumpkin_block("minecraft:tripwire_hook")]
pub struct TripwireHookBlock;

#[pumpkin_block("minecraft:tripwire")]
pub struct TripwireBlock;

/// Scans from a TripwireHook along its facing direction (up to 40 blocks) over loaded chunks
/// to find a matching opposing hook connected by tripwire blocks, returning `(other_hook_pos, wire_len)`.
async fn find_tripwire_line(
    world: &World,
    hook_pos: &BlockPos,
    facing: BlockDirection,
) -> Option<(BlockPos, i32)> {
    use pumpkin_world::block::registry::{get_block_by_state_id, get_block_id_by_state_id};
    let offset = facing.to_offset();
    let mut wire_len = 0i32;
    for step in 1..=40 {
        let p = BlockPos::new(
            hook_pos.0.x + offset.x * step,
            hook_pos.0.y,
            hook_pos.0.z + offset.z * step,
        );
        let sid = crate::entity::ai::path::loaded_state(world, p).await?;
        let bid = get_block_id_by_state_id(sid)?;
        if bid == Block::TRIPWIRE.id {
            wire_len += 1;
        } else if bid == Block::TRIPWIRE_HOOK.id {
            let b = get_block_by_state_id(sid)?;
            let other_facing = parse_dir(&prop(&b, sid, "facing"));
            if other_facing == facing.opposite() && wire_len > 0 {
                return Some((p, wire_len));
            }
            return None;
        } else {
            return None;
        }
    }
    None
}

async fn has_entity_on_wires(
    world: &World,
    hook_pos: &BlockPos,
    facing: BlockDirection,
    wire_len: i32,
) -> bool {
    let offset = facing.to_offset();
    let x1 = hook_pos.0.x + offset.x;
    let x2 = hook_pos.0.x + offset.x * wire_len;
    let z1 = hook_pos.0.z + offset.z;
    let z2 = hook_pos.0.z + offset.z * wire_len;
    let (min_x, max_x) = (x1.min(x2), x1.max(x2));
    let (min_z, max_z) = (z1.min(z2), z1.max(z2));
    let y = hook_pos.0.y;
    let on_line = |pos: pumpkin_util::math::vector3::Vector3<f64>| {
        let fp = BlockPos::floored(pos.x, pos.y + 0.1, pos.z);
        fp.0.y == y && (min_x..=max_x).contains(&fp.0.x) && (min_z..=max_z).contains(&fp.0.z)
    };
    {
        let players = world.players.read().await;
        for p in players.values() {
            if p.gamemode.load() == pumpkin_util::GameMode::Spectator {
                continue;
            }
            if on_line(p.position()) {
                return true;
            }
        }
    }
    {
        let entities = world.entities.read().await;
        for ent in entities.values() {
            if ent.get_living_entity().is_none() {
                continue;
            }
            if on_line(ent.get_entity().pos.load()) {
                return true;
            }
        }
    }
    false
}

async fn sync_hook(world: &Arc<World>, block: &Block, pos: &BlockPos) {
    let Ok((cur_block, cur_state)) = world.get_block_and_block_state(pos).await else {
        return;
    };
    if cur_block.id != block.id {
        return;
    }
    let facing = parse_dir(&prop(&cur_block, cur_state.id, "facing"));
    let was_attached = prop(&cur_block, cur_state.id, "attached") == "true";
    let was_powered = prop(&cur_block, cur_state.id, "powered") == "true";

    if let Some((other_pos, wire_len)) = find_tripwire_line(world, pos, facing).await {
        let tripped = has_entity_on_wires(world, pos, facing, wire_len).await;
        if !was_attached || tripped != was_powered {
            let next = state(
                &cur_block,
                cur_state.id,
                &[
                    ("attached", "true"),
                    ("powered", if tripped { "true" } else { "false" }),
                ],
            );
            world
                .set_block_state(pos, next, BlockFlags::NOTIFY_ALL)
                .await;
            if let Ok((ob, os)) = world.get_block_and_block_state(&other_pos).await {
                let onext = state(
                    &ob,
                    os.id,
                    &[
                        ("attached", "true"),
                        ("powered", if tripped { "true" } else { "false" }),
                    ],
                );
                world
                    .set_block_state(&other_pos, onext, BlockFlags::NOTIFY_ALL)
                    .await;
            }
            if tripped && !was_powered {
                world
                    .play_block_sound(Sound::BlockTripwireClickOn, SoundCategory::Blocks, *pos)
                    .await;
            } else if !tripped && was_powered {
                world
                    .play_block_sound(Sound::BlockTripwireClickOff, SoundCategory::Blocks, *pos)
                    .await;
            }
        }
        // Keep polling while attached so stepping on tripwire triggers promptly.
        if !world.is_block_tick_scheduled(pos, block).await {
            let delay = if tripped { 10 } else { 4 };
            world
                .schedule_block_tick(block, *pos, delay, TickPriority::Normal)
                .await;
        }
    } else if was_attached || was_powered {
        let next = state(
            &cur_block,
            cur_state.id,
            &[("attached", "false"), ("powered", "false")],
        );
        world
            .set_block_state(pos, next, BlockFlags::NOTIFY_ALL)
            .await;
    }
}

#[async_trait]
impl PumpkinBlock for TripwireHookBlock {
    async fn placed(
        &self,
        world: &Arc<World>,
        block: &Block,
        _state_id: u16,
        pos: &BlockPos,
        _old_state_id: u16,
        _notify: bool,
    ) {
        sync_hook(world, block, pos).await;
    }

    async fn on_neighbor_update(
        &self,
        world: &Arc<World>,
        block: &Block,
        pos: &BlockPos,
        _source_block: &Block,
        _notify: bool,
    ) {
        sync_hook(world, block, pos).await;
    }

    async fn on_scheduled_tick(&self, world: &Arc<World>, block: &Block, pos: &BlockPos) {
        sync_hook(world, block, pos).await;
    }

    fn can_emit_redstone_power(&self) -> bool {
        true
    }

    async fn get_weak_redstone_power(
        &self,
        block: &Block,
        _world: &World,
        _pos: &BlockPos,
        state: &BlockState,
        _direction: &BlockDirection,
    ) -> u8 {
        if prop(block, state.id, "powered") == "true" {
            15
        } else {
            0
        }
    }

    async fn get_strong_redstone_power(
        &self,
        block: &Block,
        _world: &World,
        _pos: &BlockPos,
        state: &BlockState,
        direction: &BlockDirection,
    ) -> u8 {
        if prop(block, state.id, "powered") == "true"
            && parse_dir(&prop(block, state.id, "facing")) == *direction
        {
            15
        } else {
            0
        }
    }

    async fn emits_redstone_power(
        &self,
        _block: &Block,
        _state: &BlockState,
        _direction: &BlockDirection,
    ) -> bool {
        true
    }
}

#[async_trait]
impl PumpkinBlock for TripwireBlock {
    async fn placed(
        &self,
        world: &Arc<World>,
        _block: &Block,
        _state_id: u16,
        pos: &BlockPos,
        _old_state_id: u16,
        _notify: bool,
    ) {
        notify_line_hooks(world, pos).await;
    }

    async fn on_state_replaced(
        &self,
        world: &Arc<World>,
        _block: &Block,
        pos: BlockPos,
        _old_state_id: u16,
        _moved: bool,
    ) {
        notify_line_hooks(world, &pos).await;
    }
}

async fn notify_line_hooks(world: &Arc<World>, pos: &BlockPos) {
    use pumpkin_world::block::registry::{get_block_by_state_id, get_block_id_by_state_id};
    for dir in BlockDirection::horizontal() {
        let offset = dir.to_offset();
        for step in 1..=40 {
            let p = BlockPos::new(
                pos.0.x + offset.x * step,
                pos.0.y,
                pos.0.z + offset.z * step,
            );
            let Some(sid) = crate::entity::ai::path::loaded_state(world, p).await else {
                break;
            };
            let Some(bid) = get_block_id_by_state_id(sid) else {
                break;
            };
            if bid == Block::TRIPWIRE.id {
                continue;
            }
            if bid == Block::TRIPWIRE_HOOK.id
                && let Some(b) = get_block_by_state_id(sid)
            {
                sync_hook(world, &b, &p).await;
            }
            break;
        }
    }
}
