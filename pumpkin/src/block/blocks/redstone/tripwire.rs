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

/// Scans from a TripwireHook along its facing direction (up to 40 blocks) to find a matching
/// opposing hook connected by tripwire blocks, returning `(other_hook_pos, wire_positions)`.
async fn find_tripwire_line(
    world: &World,
    hook_pos: &BlockPos,
    facing: BlockDirection,
) -> Option<(BlockPos, Vec<BlockPos>)> {
    let mut wires = Vec::new();
    for step in 1..=40 {
        let p = BlockPos::new(
            hook_pos.0.x + facing.to_offset().x * step,
            hook_pos.0.y,
            hook_pos.0.z + facing.to_offset().z * step,
        );
        let Ok((b, s)) = world.get_block_and_block_state(&p).await else {
            return None;
        };
        if b.name == "tripwire" {
            wires.push(p);
        } else if b.name == "tripwire_hook" {
            let other_facing = parse_dir(&prop(&b, s.id, "facing"));
            if other_facing == facing.opposite() && !wires.is_empty() {
                return Some((p, wires));
            }
            return None;
        } else {
            return None;
        }
    }
    None
}

async fn has_entity_on_wires(world: &World, wires: &[BlockPos]) -> bool {
    let players: Vec<_> = world.players.read().await.values().cloned().collect();
    for p in players {
        let fp = BlockPos::floored(p.position().x, p.position().y + 0.1, p.position().z);
        if wires.contains(&fp) {
            return true;
        }
    }
    let entities: Vec<_> = world.entities.read().await.values().cloned().collect();
    for ent in entities {
        if ent.get_living_entity().is_none() {
            continue;
        }
        let pos = ent.get_entity().pos.load();
        let fp = BlockPos::floored(pos.x, pos.y + 0.1, pos.z);
        if wires.contains(&fp) {
            return true;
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

    if let Some((other_pos, wires)) = find_tripwire_line(world, pos, facing).await {
        let tripped = has_entity_on_wires(world, &wires).await;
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
    for dir in BlockDirection::horizontal() {
        for step in 1..=40 {
            let p = BlockPos::new(
                pos.0.x + dir.to_offset().x * step,
                pos.0.y,
                pos.0.z + dir.to_offset().z * step,
            );
            let Ok(b) = world.get_block(&p).await else {
                break;
            };
            if b.name == "tripwire" {
                continue;
            }
            if b.name == "tripwire_hook" {
                sync_hook(world, &b, &p).await;
            }
            break;
        }
    }
}
