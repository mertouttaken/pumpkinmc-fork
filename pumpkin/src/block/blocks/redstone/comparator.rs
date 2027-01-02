use std::sync::Arc;

use async_trait::async_trait;
use pumpkin_data::{
    block::{
        Block, BlockProperties, BlockState, Boolean, ComparatorLikeProperties, ComparatorMode,
        HorizontalFacing,
    },
    item::Item,
    sound::{Sound, SoundCategory},
};
use pumpkin_macros::pumpkin_block;
use pumpkin_protocol::server::play::SUseItemOn;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::{
    block::{BlockDirection, HorizontalFacingExt},
    chunk::TickPriority,
};

use crate::{
    block::{fixtures::prop, pumpkin_block::PumpkinBlock, registry::BlockActionResult},
    entity::player::Player,
    server::Server,
    world::{BlockFlags, World},
};

use super::{diode_get_input_strength, get_weak_power, is_diode};

type ComparatorProps = ComparatorLikeProperties;

#[pumpkin_block("minecraft:comparator")]
pub struct ComparatorBlock;

/// Fast check used by `World::set_block_state` to avoid scanning for comparators
/// when unrelated blocks change.
pub fn has_comparator_output(name: &str) -> bool {
    matches!(
        name,
        "chest"
            | "trapped_chest"
            | "barrel"
            | "hopper"
            | "dispenser"
            | "dropper"
            | "furnace"
            | "blast_furnace"
            | "smoker"
            | "brewing_stand"
            | "crafter"
            | "water_cauldron"
            | "powder_snow_cauldron"
            | "lava_cauldron"
            | "cauldron"
            | "composter"
            | "cake"
            | "jukebox"
            | "decorated_pot"
            | "lectern"
            | "chiseled_bookshelf"
            | "bee_nest"
            | "beehive"
            | "end_portal_frame"
            | "respawn_anchor"
            | "sculk_sensor"
            | "calibrated_sculk_sensor"
    ) || name.ends_with("shulker_box")
        || name.ends_with("copper_bulb")
}

#[async_trait]
impl PumpkinBlock for ComparatorBlock {
    async fn on_place(
        &self,
        _server: &Server,
        _world: &World,
        block: &Block,
        _face: &BlockDirection,
        _block_pos: &BlockPos,
        _use_item_on: &SUseItemOn,
        player_direction: &HorizontalFacing,
        _other: bool,
    ) -> u16 {
        let mut props = ComparatorProps::default(block);
        props.facing = player_direction.opposite();
        props.mode = ComparatorMode::Compare;
        props.powered = Boolean::False;
        props.to_state_id(block)
    }

    async fn placed(
        &self,
        world: &Arc<World>,
        block: &Block,
        state_id: u16,
        pos: &BlockPos,
        _old_state_id: u16,
        _notify: bool,
    ) {
        let props = ComparatorProps::from_state_id(state_id, block);
        maybe_schedule_tick(props, world, block, pos).await;
    }

    async fn on_neighbor_update(
        &self,
        world: &Arc<World>,
        block: &Block,
        pos: &BlockPos,
        _source_block: &Block,
        _notify: bool,
    ) {
        let Ok(state) = world.get_block_state(pos).await else {
            return;
        };
        let props = ComparatorProps::from_state_id(state.id, block);
        maybe_schedule_tick(props, world, block, pos).await;
    }

    async fn on_scheduled_tick(&self, world: &Arc<World>, block: &Block, pos: &BlockPos) {
        let Ok((current_block, state)) = world.get_block_and_block_state(pos).await else {
            return;
        };
        if current_block.id != block.id {
            return;
        }
        let mut props = ComparatorProps::from_state_id(state.id, block);
        let new_output = calculate_output(props, world, pos).await;
        let old_output = world.get_comparator_output(pos);
        let new_powered = new_output > 0;

        if new_output != old_output || new_powered != props.powered.to_bool() {
            world.set_comparator_output(*pos, new_output);
            props.powered = Boolean::from_bool(new_powered);
            world
                .set_block_state(pos, props.to_state_id(block), BlockFlags::NOTIFY_LISTENERS)
                .await;
            notify_front(props.facing, world, block, pos).await;
        }
    }

    async fn normal_use(
        &self,
        block: &Block,
        _player: &Player,
        location: BlockPos,
        _server: &Server,
        world: &Arc<World>,
    ) {
        toggle_mode(block, world, location).await;
    }

    async fn use_with_item(
        &self,
        block: &Block,
        _player: &Player,
        location: BlockPos,
        _item: &Item,
        _server: &Server,
        world: &Arc<World>,
    ) -> BlockActionResult {
        toggle_mode(block, world, location).await;
        BlockActionResult::Consume
    }

    async fn on_state_replaced(
        &self,
        world: &Arc<World>,
        block: &Block,
        pos: BlockPos,
        old_state_id: u16,
        moved: bool,
    ) {
        if moved {
            return;
        }
        let props = ComparatorProps::from_state_id(old_state_id, block);
        let had_output = world.remove_comparator_output(&pos) > 0;
        if had_output || props.powered.to_bool() {
            notify_front(props.facing, world, block, &pos).await;
        }
    }

    fn can_emit_redstone_power(&self) -> bool {
        true
    }

    async fn get_weak_redstone_power(
        &self,
        block: &Block,
        world: &World,
        pos: &BlockPos,
        state: &BlockState,
        direction: &BlockDirection,
    ) -> u8 {
        let props = ComparatorProps::from_state_id(state.id, block);
        if props.powered.to_bool() && &props.facing.to_block_direction() == direction {
            world.get_comparator_output(pos)
        } else {
            0
        }
    }

    async fn get_strong_redstone_power(
        &self,
        block: &Block,
        world: &World,
        pos: &BlockPos,
        state: &BlockState,
        direction: &BlockDirection,
    ) -> u8 {
        self.get_weak_redstone_power(block, world, pos, state, direction)
            .await
    }

    async fn emits_redstone_power(
        &self,
        block: &Block,
        state: &BlockState,
        direction: &BlockDirection,
    ) -> bool {
        let props = ComparatorProps::from_state_id(state.id, block);
        let facing = props.facing.to_block_direction();
        facing == *direction || facing == direction.opposite()
    }
}

async fn toggle_mode(block: &Block, world: &Arc<World>, pos: BlockPos) {
    let Ok(state) = world.get_block_state(&pos).await else {
        return;
    };
    let mut props = ComparatorProps::from_state_id(state.id, block);
    props.mode = match props.mode {
        ComparatorMode::Compare => ComparatorMode::Subtract,
        ComparatorMode::Subtract => ComparatorMode::Compare,
    };
    world
        .set_block_state(&pos, props.to_state_id(block), BlockFlags::NOTIFY_LISTENERS)
        .await;
    world
        .play_block_sound(Sound::BlockComparatorClick, SoundCategory::Blocks, pos)
        .await;
    maybe_schedule_tick(props, world, block, &pos).await;
}

async fn maybe_schedule_tick(
    props: ComparatorProps,
    world: &Arc<World>,
    block: &Block,
    pos: &BlockPos,
) {
    if !pumpkin_config::advanced_config()
        .redstone
        .comparator_enabled
    {
        return;
    }
    if world.is_block_tick_scheduled(pos, block).await {
        return;
    }
    let desired = calculate_output(props, world, pos).await;
    let current = world.get_comparator_output(pos);
    if desired != current || (desired > 0) != props.powered.to_bool() {
        let front = pos.offset(props.facing.opposite().to_block_direction().to_offset());
        let priority = if world.get_block(&front).await.is_ok_and(|b| is_diode(&b)) {
            TickPriority::High
        } else {
            TickPriority::Normal
        };
        world.schedule_block_tick(block, *pos, 2, priority).await;
    }
}

async fn notify_front(facing: HorizontalFacing, world: &Arc<World>, block: &Block, pos: &BlockPos) {
    let out_dir = facing.opposite().to_block_direction();
    let front = pos.offset(out_dir.to_offset());
    if let Ok(front_block) = world.get_block(&front).await {
        world
            .block_registry
            .on_neighbor_update(world, &front_block, &front, block, false)
            .await;
    }
    world
        .update_neighbors(&front, Some(&out_dir.opposite()))
        .await;
}

async fn calculate_output(props: ComparatorProps, world: &World, pos: &BlockPos) -> u8 {
    let input = get_input_strength(props.facing, world, pos).await;
    let side = get_side_strength(props.facing, world, pos).await;
    match props.mode {
        ComparatorMode::Compare => {
            if input >= side {
                input
            } else {
                0
            }
        }
        ComparatorMode::Subtract => input.saturating_sub(side),
    }
}

async fn get_input_strength(facing: HorizontalFacing, world: &World, pos: &BlockPos) -> u8 {
    let back_dir = facing.to_block_direction();
    let back_pos = pos.offset(back_dir.to_offset());
    let mut power = diode_get_input_strength(world, pos, &back_dir).await;

    let Ok((back_block, back_state)) = world.get_block_and_block_state(&back_pos).await else {
        return power;
    };

    if let Some(analog) = read_analog_signal(world, &back_pos, &back_block, back_state.id).await {
        power = analog;
    } else if power < 15 && back_state.is_solid {
        // Vanilla rule: comparators read container/analog signal through a single solid block.
        let far_pos = back_pos.offset(back_dir.to_offset());
        let mut signal =
            if let Ok((far_block, far_state)) = world.get_block_and_block_state(&far_pos).await {
                read_analog_signal(world, &far_pos, &far_block, far_state.id).await
            } else {
                None
            };
        // The frame faces away from the supporting block. Release the entity
        // registry before reading the frame contents.
        let frame = {
            use pumpkin_data::entity::EntityType;
            let entities = world.entities.read().await;
            let mut frames = entities
                .of_type(EntityType::ITEM_FRAME)
                .chain(entities.of_type(EntityType::GLOW_ITEM_FRAME))
                .filter(|entity| {
                    let e = entity.get_entity();
                    e.block_pos.load() == far_pos
                        && e.spawn_data.load(std::sync::atomic::Ordering::Relaxed)
                            == back_dir as i32
                });
            let first = frames.next().cloned();
            if frames.next().is_none() { first } else { None }
        };
        if let Some(entity) = frame
            && let Some(mob) = entity.mob()
        {
            let data = mob.animal.lock().await;
            let value = if data.gear[0].is_some() {
                data.rotation.rem_euclid(8) as u8 + 1
            } else {
                0
            };
            signal = Some(value.max(signal.unwrap_or(0)));
        }
        if let Some(value) = signal {
            power = value;
        }
    }

    power.min(15)
}

async fn get_side_strength(facing: HorizontalFacing, world: &World, pos: &BlockPos) -> u8 {
    let sides = match facing {
        HorizontalFacing::North | HorizontalFacing::South => {
            [BlockDirection::East, BlockDirection::West]
        }
        HorizontalFacing::East | HorizontalFacing::West => {
            [BlockDirection::North, BlockDirection::South]
        }
    };
    let mut max_side = 0u8;
    for dir in sides {
        let side_pos = pos.offset(dir.to_offset());
        let Ok((block, state)) = world.get_block_and_block_state(&side_pos).await else {
            continue;
        };
        if block == Block::REDSTONE_WIRE
            || block == Block::REDSTONE_BLOCK
            || block == Block::REPEATER
            || block == Block::COMPARATOR
        {
            let p = get_weak_power(&block, &state, world, &side_pos, &dir, true).await;
            max_side = max_side.max(p);
        }
    }
    max_side
}

async fn read_analog_signal(
    world: &World,
    pos: &BlockPos,
    block: &Block,
    state_id: u16,
) -> Option<u8> {
    match block.name {
        "chest" | "trapped_chest" | "barrel" | "hopper" | "dispenser" | "dropper" | "furnace"
        | "blast_furnace" | "smoker" | "brewing_stand" => {
            Some(container_signal(world, pos, false).await)
        }
        "crafter" => Some(container_signal(world, pos, true).await),
        name if name.ends_with("shulker_box") => Some(container_signal(world, pos, false).await),
        "cauldron" => Some(0),
        "lava_cauldron" => Some(3),
        "water_cauldron" | "powder_snow_cauldron" => Some(
            prop(block, state_id, "level")
                .parse::<u8>()
                .unwrap_or(0)
                .min(3),
        ),
        "composter" => Some(
            prop(block, state_id, "level")
                .parse::<u8>()
                .unwrap_or(0)
                .min(8),
        ),
        "cake" => {
            let bites = prop(block, state_id, "bites")
                .parse::<u8>()
                .unwrap_or(0)
                .min(6);
            Some((7 - bites) * 2)
        }
        "jukebox" => Some(if prop(block, state_id, "has_record") == "true" {
            15
        } else {
            0
        }),
        "lectern" | "decorated_pot" => Some(world.devices.signal(*pos)),
        "chiseled_bookshelf" => {
            let mut count = 0u8;
            for key in [
                "slot_0_occupied",
                "slot_1_occupied",
                "slot_2_occupied",
                "slot_3_occupied",
                "slot_4_occupied",
                "slot_5_occupied",
            ] {
                if prop(block, state_id, key) == "true" {
                    count += 1;
                }
            }
            Some(count)
        }
        "bee_nest" | "beehive" => Some(
            prop(block, state_id, "honey_level")
                .parse::<u8>()
                .unwrap_or(0)
                .min(5),
        ),
        "end_portal_frame" => Some(if prop(block, state_id, "eye") == "true" {
            15
        } else {
            0
        }),
        "respawn_anchor" => {
            let charges = prop(block, state_id, "charges").parse::<u8>().unwrap_or(0);
            Some(match charges {
                0 => 0,
                1 => 3,
                2 => 7,
                3 => 11,
                _ => 15,
            })
        }
        "sculk_sensor" | "calibrated_sculk_sensor" => Some(
            prop(block, state_id, "power")
                .parse::<u8>()
                .unwrap_or(0)
                .min(15),
        ),
        name if name.ends_with("copper_bulb") => Some(if prop(block, state_id, "lit") == "true" {
            15
        } else {
            0
        }),
        _ => None,
    }
}

async fn container_signal(world: &World, pos: &BlockPos, is_crafter: bool) -> u8 {
    let container = {
        let all = world.open_containers.read().await;
        all.by_pos(*pos).map(|(_, c)| c.contents())
    };
    let Some(container) = container else {
        return 0;
    };
    let locked = container.lock().await;
    let slots = locked.all_slots_ref();
    if slots.is_empty() {
        return 0;
    }
    if is_crafter {
        // Disabled and occupied inputs both contribute to comparator output.
        let mask = locked.disabled_slots();
        let occupied = slots
            .iter()
            .take(9)
            .enumerate()
            .filter(|(i, s)| s.is_some() || mask & (1 << i) != 0)
            .count();
        return (occupied as u8).min(9);
    }
    let mut non_empty = 0usize;
    let mut fill_sum = 0.0f32;
    for slot in slots.iter() {
        if let Some(stack) = slot {
            non_empty += 1;
            let max_stack = f32::from(stack.item.components.max_stack_size.max(1));
            fill_sum += f32::from(stack.item_count) / max_stack;
        }
    }
    if non_empty == 0 {
        return 0;
    }
    let ratio = fill_sum / (slots.len() as f32);
    (1 + (ratio * 14.0).floor() as u8).min(15)
}
