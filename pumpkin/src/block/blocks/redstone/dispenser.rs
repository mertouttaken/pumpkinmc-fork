use std::sync::Arc;

use async_trait::async_trait;
use pumpkin_data::{
    block::{
        Block, BlockProperties, Boolean, CrafterLikeProperties, DispenserLikeProperties,
        HorizontalFacing, Orientation,
    },
    entity::EntityType,
    item::Item,
    screen::WindowType,
    sound::{Sound, SoundCategory},
};
use pumpkin_inventory::{Container, Crafter, Dispenser};
use pumpkin_macros::pumpkin_block;
use pumpkin_protocol::server::play::SUseItemOn;
use pumpkin_util::math::{position::BlockPos, vector3::Vector3};
use pumpkin_world::{
    block::{BlockDirection, FacingExt, HorizontalFacingExt},
    chunk::TickPriority,
    item::ItemStack,
};

use crate::{
    block::{
        blocks::{standard_open_container, tnt::TNTBlock},
        fixtures::{prop, state},
        pumpkin_block::PumpkinBlock,
        registry::BlockActionResult,
    },
    entity::{EntityBase, item::ItemEntity, player::Player, tnt::TNTEntity},
    server::Server,
    world::{BlockFlags, World},
};

use super::block_receives_redstone_power;

type DispenserProps = DispenserLikeProperties;
type CrafterProps = CrafterLikeProperties;

#[pumpkin_block("minecraft:dispenser")]
pub struct DispenserBlock;

#[pumpkin_block("minecraft:dropper")]
pub struct DropperBlock;

#[pumpkin_block("minecraft:crafter")]
pub struct CrafterBlock;

#[async_trait]
impl PumpkinBlock for DispenserBlock {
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
        let mut props = DispenserProps::default(block);
        props.facing = player_direction.to_block_direction().opposite().to_facing();
        props.triggered = Boolean::False;
        props.to_state_id(block)
    }

    async fn normal_use(
        &self,
        block: &Block,
        player: &Player,
        pos: BlockPos,
        server: &Server,
        _world: &Arc<World>,
    ) {
        standard_open_container::<Dispenser>(block, player, pos, server, WindowType::Generic3x3)
            .await;
    }

    async fn use_with_item(
        &self,
        block: &Block,
        player: &Player,
        pos: BlockPos,
        _item: &Item,
        server: &Server,
        _world: &Arc<World>,
    ) -> BlockActionResult {
        standard_open_container::<Dispenser>(block, player, pos, server, WindowType::Generic3x3)
            .await;
        BlockActionResult::Consume
    }

    async fn on_neighbor_update(
        &self,
        world: &Arc<World>,
        block: &Block,
        pos: &BlockPos,
        _source_block: &Block,
        _notify: bool,
    ) {
        update_dispenser_trigger(world, block, pos).await;
    }

    async fn on_scheduled_tick(&self, world: &Arc<World>, block: &Block, pos: &BlockPos) {
        trigger_dispenser_or_dropper(world, block, pos, false).await;
    }
}

#[async_trait]
impl PumpkinBlock for DropperBlock {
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
        let mut props = DispenserProps::default(block);
        props.facing = player_direction.to_block_direction().opposite().to_facing();
        props.triggered = Boolean::False;
        props.to_state_id(block)
    }

    async fn normal_use(
        &self,
        block: &Block,
        player: &Player,
        pos: BlockPos,
        server: &Server,
        _world: &Arc<World>,
    ) {
        standard_open_container::<Dispenser>(block, player, pos, server, WindowType::Generic3x3)
            .await;
    }

    async fn use_with_item(
        &self,
        block: &Block,
        player: &Player,
        pos: BlockPos,
        _item: &Item,
        server: &Server,
        _world: &Arc<World>,
    ) -> BlockActionResult {
        standard_open_container::<Dispenser>(block, player, pos, server, WindowType::Generic3x3)
            .await;
        BlockActionResult::Consume
    }

    async fn on_neighbor_update(
        &self,
        world: &Arc<World>,
        block: &Block,
        pos: &BlockPos,
        _source_block: &Block,
        _notify: bool,
    ) {
        update_dispenser_trigger(world, block, pos).await;
    }

    async fn on_scheduled_tick(&self, world: &Arc<World>, block: &Block, pos: &BlockPos) {
        trigger_dispenser_or_dropper(world, block, pos, true).await;
    }
}

#[async_trait]
impl PumpkinBlock for CrafterBlock {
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
        let mut props = CrafterProps::default(block);
        props.orientation = match player_direction.opposite() {
            HorizontalFacing::North => Orientation::NorthUp,
            HorizontalFacing::South => Orientation::SouthUp,
            HorizontalFacing::East => Orientation::EastUp,
            HorizontalFacing::West => Orientation::WestUp,
        };
        props.crafting = Boolean::False;
        props.triggered = Boolean::False;
        props.to_state_id(block)
    }

    async fn normal_use(
        &self,
        block: &Block,
        player: &Player,
        pos: BlockPos,
        server: &Server,
        _world: &Arc<World>,
    ) {
        standard_open_container::<Crafter>(block, player, pos, server, WindowType::Crafter3x3)
            .await;
    }

    async fn use_with_item(
        &self,
        block: &Block,
        player: &Player,
        pos: BlockPos,
        _item: &Item,
        server: &Server,
        _world: &Arc<World>,
    ) -> BlockActionResult {
        standard_open_container::<Crafter>(block, player, pos, server, WindowType::Crafter3x3)
            .await;
        BlockActionResult::Consume
    }

    async fn on_neighbor_update(
        &self,
        world: &Arc<World>,
        block: &Block,
        pos: &BlockPos,
        _source_block: &Block,
        _notify: bool,
    ) {
        let rs = &pumpkin_config::advanced_config().redstone;
        if !rs.crafter_enabled {
            return;
        }
        let Ok(state) = world.get_block_state(pos).await else {
            return;
        };
        let mut props = CrafterProps::from_state_id(state.id, block);
        let powered = block_receives_redstone_power(world, pos).await;
        let triggered = props.triggered.to_bool();

        if powered && !triggered {
            props.triggered = Boolean::True;
            props.crafting = Boolean::True;
            world
                .set_block_state(pos, props.to_state_id(block), BlockFlags::NOTIFY_LISTENERS)
                .await;
            world
                .schedule_block_tick(
                    block,
                    *pos,
                    rs.dispenser_trigger_delay_ticks,
                    TickPriority::Normal,
                )
                .await;
        } else if !powered && triggered {
            props.triggered = Boolean::False;
            props.crafting = Boolean::False;
            world
                .set_block_state(pos, props.to_state_id(block), BlockFlags::NOTIFY_LISTENERS)
                .await;
        }
    }

    async fn on_scheduled_tick(&self, world: &Arc<World>, block: &Block, pos: &BlockPos) {
        trigger_crafter(world, block, pos).await;
    }
}

async fn update_dispenser_trigger(world: &Arc<World>, block: &Block, pos: &BlockPos) {
    let rs = &pumpkin_config::advanced_config().redstone;
    if (block.name == "dispenser" && !rs.dispenser_enabled)
        || (block.name == "dropper" && !rs.dropper_enabled)
    {
        return;
    }
    let Ok(state) = world.get_block_state(pos).await else {
        return;
    };
    let mut props = DispenserProps::from_state_id(state.id, block);
    // Vanilla quasi-connectivity: dispenser/dropper reacts to power at pos or pos.up().
    let powered = block_receives_redstone_power(world, pos).await
        || block_receives_redstone_power(world, &pos.up()).await;
    let triggered = props.triggered.to_bool();

    if powered && !triggered {
        props.triggered = Boolean::True;
        world
            .set_block_state(pos, props.to_state_id(block), BlockFlags::NOTIFY_LISTENERS)
            .await;
        world
            .schedule_block_tick(
                block,
                *pos,
                rs.dispenser_trigger_delay_ticks,
                TickPriority::Normal,
            )
            .await;
    } else if !powered && triggered {
        props.triggered = Boolean::False;
        world
            .set_block_state(pos, props.to_state_id(block), BlockFlags::NOTIFY_LISTENERS)
            .await;
    }
}

async fn find_container_at(
    world: &World,
    pos: BlockPos,
) -> Option<Arc<tokio::sync::Mutex<Box<dyn Container>>>> {
    let all = world.open_containers.read().await;
    all.values()
        .find(|c| c.is_location(pos))
        .map(pumpkin_inventory::OpenContainer::contents)
}

/// Inserts as much of `stack` as possible into `dst` (up to 9/27/54 slots, skipping crafter output slot 9).
/// Returns the remaining count that did not fit.
fn insert_into_container(
    dst: &mut dyn Container,
    stack: &ItemStack,
    max_slots: Option<usize>,
) -> u8 {
    let mut remaining = stack.item_count;
    let max_stack = stack.item.components.max_stack_size.max(1);
    let mut slots = dst.all_slots();
    let limit = max_slots.map_or(slots.len(), |n| n.min(slots.len()));

    // First pass: merge into existing matching stacks.
    for slot in slots.iter_mut().take(limit) {
        if remaining == 0 {
            return 0;
        }
        if let Some(existing) = slot.as_mut()
            && *existing == *stack
            && existing.item_count < max_stack
        {
            let space = max_stack - existing.item_count;
            let add = remaining.min(space);
            existing.item_count += add;
            remaining -= add;
        }
    }
    // Second pass: place into empty slots.
    for slot in slots.iter_mut().take(limit) {
        if remaining == 0 {
            return 0;
        }
        if slot.is_none() {
            let add = remaining.min(max_stack);
            let mut placed = stack.clone();
            placed.item_count = add;
            **slot = Some(placed);
            remaining -= add;
        }
    }
    remaining
}

async fn spawn_ejected_item(
    world: &Arc<World>,
    origin: BlockPos,
    dir: BlockDirection,
    stack: ItemStack,
) {
    let offset = dir.to_offset();
    let spawn_pos = Vector3::new(
        f64::from(origin.0.x) + 0.5 + f64::from(offset.x) * 0.7,
        f64::from(origin.0.y) + 0.5 + f64::from(offset.y) * 0.7
            - if offset.y == 0 { 0.125 } else { 0.0 },
        f64::from(origin.0.z) + 0.5 + f64::from(offset.z) * 0.7,
    );
    let entity = world.create_entity(spawn_pos, EntityType::ITEM);
    let item_entity = Arc::new(ItemEntity::from_stack(entity, stack).await);
    let speed = 0.2 + rand::random::<f64>() * 0.1;
    let spread = || (rand::random::<f64>() - 0.5) * 0.04;
    item_entity
        .get_entity()
        .set_velocity(Vector3::new(
            f64::from(offset.x) * speed + spread(),
            f64::from(offset.y) * speed + 0.1 + spread(),
            f64::from(offset.z) * speed + spread(),
        ))
        .await;
    world.spawn_entity(item_entity.clone()).await;
    item_entity.send_meta_packet().await;
}

async fn trigger_dispenser_or_dropper(
    world: &Arc<World>,
    block: &Block,
    pos: &BlockPos,
    is_dropper: bool,
) {
    let Ok((current_block, state)) = world.get_block_and_block_state(pos).await else {
        return;
    };
    if current_block.id != block.id {
        return;
    }
    let props = DispenserProps::from_state_id(state.id, block);
    let dir = props.facing.to_block_direction();
    let front = pos.offset(dir.to_offset());

    let Some(container) = find_container_at(world, *pos).await else {
        world
            .play_block_sound(Sound::BlockDispenserFail, SoundCategory::Blocks, *pos)
            .await;
        return;
    };

    // Reservoir sampling across the 9 slots: O(9), zero heap allocation.
    let chosen: Option<(usize, ItemStack)> = {
        let mut locked = container.lock().await;
        let slots = locked.all_slots();
        let mut selected: Option<usize> = None;
        let mut seen = 0u32;
        for (i, slot) in slots.iter().take(9).enumerate() {
            if slot.is_some() {
                seen += 1;
                if rand::random::<u32>() % seen == 0 {
                    selected = Some(i);
                }
            }
        }
        selected.and_then(|i| {
            let stack = slots[i].as_ref()?.clone();
            Some((i, stack))
        })
    };

    let Some((slot_idx, chosen_stack)) = chosen else {
        world
            .play_block_sound(Sound::BlockDispenserFail, SoundCategory::Blocks, *pos)
            .await;
        return;
    };

    if is_dropper {
        let mut single = chosen_stack.clone();
        single.item_count = 1;
        if let Some(dst_container) = find_container_at(world, front).await {
            if Arc::ptr_eq(&container, &dst_container) {
                return;
            }
            let is_dst_crafter = world
                .get_block(&front)
                .await
                .is_ok_and(|b| b.name == "crafter");
            let leftover = {
                let mut dst_locked = dst_container.lock().await;
                insert_into_container(&mut **dst_locked, &single, is_dst_crafter.then_some(9))
            };
            if leftover == 0 {
                decrement_slot(&container, slot_idx, None).await;
                world
                    .play_block_sound(Sound::BlockDispenserDispense, SoundCategory::Blocks, *pos)
                    .await;
                world.update_comparators(pos).await;
                world.update_comparators(&front).await;
            }
            // Vanilla dropper does NOT drop onto the ground if facing a full container.
            return;
        }
        decrement_slot(&container, slot_idx, None).await;
        spawn_ejected_item(world, *pos, dir, single).await;
        world
            .play_block_sound(Sound::BlockDispenserDispense, SoundCategory::Blocks, *pos)
            .await;
        world.update_comparators(pos).await;
        return;
    }

    // Dispenser special item behaviors before default item ejection.
    let allow_tnt_fluids = pumpkin_config::advanced_config()
        .redstone
        .dispenser_tnt_and_fluids;
    let key = chosen_stack.item.registry_key;
    match key {
        "tnt" if allow_tnt_fluids => {
            decrement_slot(&container, slot_idx, None).await;
            let spawn_pos = Vector3::new(
                f64::from(front.0.x) + 0.5,
                f64::from(front.0.y),
                f64::from(front.0.z) + 0.5,
            );
            let entity = world.create_entity(spawn_pos, EntityType::TNT);
            let tnt = Arc::new(TNTEntity::new(entity, 4.0, 80));
            world.spawn_entity(tnt.clone()).await;
            tnt.send_meta_packet().await;
            world
                .play_block_sound(Sound::EntityTntPrimed, SoundCategory::Blocks, front)
                .await;
            world.update_comparators(pos).await;
            return;
        }
        "water_bucket" | "lava_bucket" if allow_tnt_fluids => {
            if world
                .get_block_state(&front)
                .await
                .is_ok_and(|s| s.air || s.replaceable)
            {
                let fluid_block = if key == "water_bucket" {
                    Block::WATER
                } else {
                    Block::LAVA
                };
                world
                    .set_block_state(&front, fluid_block.default_state_id, BlockFlags::NOTIFY_ALL)
                    .await;
                let empty_bucket = ItemStack::new(1, Item::BUCKET);
                decrement_slot(&container, slot_idx, Some(empty_bucket)).await;
                world
                    .play_block_sound(Sound::BlockDispenserDispense, SoundCategory::Blocks, *pos)
                    .await;
                world.update_comparators(pos).await;
                return;
            }
        }
        "bucket" if allow_tnt_fluids => {
            if let Ok((fb, fs)) = world.get_block_and_block_state(&front).await
                && matches!(fb.name, "water" | "lava")
                && prop(&fb, fs.id, "level") == "0"
            {
                let filled = if fb.name == "water" {
                    ItemStack::new(1, Item::WATER_BUCKET)
                } else {
                    ItemStack::new(1, Item::LAVA_BUCKET)
                };
                world
                    .set_block_state(&front, Block::AIR.default_state_id, BlockFlags::NOTIFY_ALL)
                    .await;
                decrement_slot(&container, slot_idx, Some(filled)).await;
                world
                    .play_block_sound(Sound::BlockDispenserDispense, SoundCategory::Blocks, *pos)
                    .await;
                world.update_comparators(pos).await;
                return;
            }
        }
        "bone_meal" => {
            if try_bonemeal_block(world, &front).await {
                decrement_slot(&container, slot_idx, None).await;
                world
                    .play_block_sound(Sound::BlockDispenserDispense, SoundCategory::Blocks, *pos)
                    .await;
                world.update_comparators(pos).await;
                return;
            }
        }
        "flint_and_steel" if allow_tnt_fluids => {
            if let Ok((fb, fs)) = world.get_block_and_block_state(&front).await {
                if fb.id == Block::TNT.id {
                    TNTBlock::prime(world, &front).await;
                    world
                        .play_block_sound(
                            Sound::BlockDispenserDispense,
                            SoundCategory::Blocks,
                            *pos,
                        )
                        .await;
                    return;
                }
                if fs.air
                    && world
                        .get_block_state(&front.down())
                        .await
                        .is_ok_and(|s| s.is_solid)
                {
                    world
                        .set_block_state(
                            &front,
                            Block::FIRE.default_state_id,
                            BlockFlags::NOTIFY_ALL,
                        )
                        .await;
                    world
                        .play_block_sound(
                            Sound::BlockDispenserDispense,
                            SoundCategory::Blocks,
                            *pos,
                        )
                        .await;
                    return;
                }
            }
        }
        _ => {}
    }

    // Default dispenser behavior: eject 1 item in facing direction.
    let mut single = chosen_stack;
    single.item_count = 1;
    decrement_slot(&container, slot_idx, None).await;
    spawn_ejected_item(world, *pos, dir, single).await;
    world
        .play_block_sound(Sound::BlockDispenserDispense, SoundCategory::Blocks, *pos)
        .await;
    world.update_comparators(pos).await;
}

async fn decrement_slot(
    container: &Arc<tokio::sync::Mutex<Box<dyn Container>>>,
    slot_idx: usize,
    replacement: Option<ItemStack>,
) {
    let mut locked = container.lock().await;
    let mut slots = locked.all_slots();
    if let Some(slot) = slots.get_mut(slot_idx)
        && let Some(stack) = slot.as_mut()
    {
        if stack.item_count <= 1 {
            **slot = replacement;
        } else {
            stack.item_count -= 1;
            if let Some(rep) = replacement {
                // Try placing replacement bucket in an empty slot if stacked.
                for other in slots.iter_mut().take(9) {
                    if other.is_none() {
                        **other = Some(rep);
                        break;
                    }
                }
            }
        }
    }
}

async fn try_bonemeal_block(world: &Arc<World>, pos: &BlockPos) -> bool {
    let Ok((b, s)) = world.get_block_and_block_state(pos).await else {
        return false;
    };
    let max = match b.name {
        "wheat" | "potatoes" | "carrots" | "pumpkin_stem" | "melon_stem" => 7u8,
        "beetroots" | "sweet_berry_bush" => 3u8,
        "cocoa" => 2u8,
        _ => return false,
    };
    let age = prop(&b, s.id, "age").parse::<u8>().unwrap_or(0);
    if age >= max {
        return false;
    }
    let step = if max == 7 {
        2 + rand::random::<u8>() % 4
    } else {
        1
    };
    let next = state(&b, s.id, &[("age", &(age + step).min(max).to_string())]);
    world
        .set_block_state(pos, next, BlockFlags::NOTIFY_ALL)
        .await;
    true
}

fn orientation_front(orientation: Orientation) -> BlockDirection {
    match orientation {
        Orientation::DownEast
        | Orientation::DownNorth
        | Orientation::DownSouth
        | Orientation::DownWest => BlockDirection::Down,
        Orientation::UpEast | Orientation::UpNorth | Orientation::UpSouth | Orientation::UpWest => {
            BlockDirection::Up
        }
        Orientation::NorthUp => BlockDirection::North,
        Orientation::SouthUp => BlockDirection::South,
        Orientation::EastUp => BlockDirection::East,
        Orientation::WestUp => BlockDirection::West,
    }
}

async fn trigger_crafter(world: &Arc<World>, block: &Block, pos: &BlockPos) {
    let Ok((current_block, state)) = world.get_block_and_block_state(pos).await else {
        return;
    };
    if current_block.id != block.id {
        return;
    }
    let mut props = CrafterProps::from_state_id(state.id, block);
    let dir = orientation_front(props.orientation);
    let front = pos.offset(dir.to_offset());

    let Some(container) = find_container_at(world, *pos).await else {
        props.crafting = Boolean::False;
        world
            .set_block_state(pos, props.to_state_id(block), BlockFlags::NOTIFY_LISTENERS)
            .await;
        world
            .play_block_sound(Sound::BlockCrafterFail, SoundCategory::Blocks, *pos)
            .await;
        return;
    };

    let crafted: Option<ItemStack> = {
        let mut locked = container.lock().await;
        let result = {
            let slots_ref = locked.all_slots_ref();
            let mut grid: [[Option<&ItemStack>; 3]; 3] = [[None; 3]; 3];
            for (i, slot) in slots_ref.iter().take(9).enumerate() {
                grid[i / 3][i % 3] = *slot;
            }
            pumpkin_inventory::crafting::check_if_matches_crafting(grid)
        };
        if let Some(output) = result {
            let mut slots = locked.all_slots();
            for slot in slots.iter_mut().take(9) {
                if let Some(stack) = slot.as_mut() {
                    let remainder = match stack.item.registry_key {
                        "water_bucket" | "lava_bucket" | "milk_bucket" => {
                            Some(ItemStack::new(1, Item::BUCKET))
                        }
                        "honey_bottle" | "potion" => Some(ItemStack::new(1, Item::GLASS_BOTTLE)),
                        _ => None,
                    };
                    if stack.item_count <= 1 {
                        **slot = remainder;
                    } else {
                        stack.item_count -= 1;
                    }
                }
            }
            // Refresh preview output slot (index 9) if present.
            if slots.len() > 9 {
                *slots[9] = None;
            }
            Some(output)
        } else {
            None
        }
    };

    props.crafting = Boolean::False;
    world
        .set_block_state(pos, props.to_state_id(block), BlockFlags::NOTIFY_LISTENERS)
        .await;

    let Some(mut output) = crafted else {
        world
            .play_block_sound(Sound::BlockCrafterFail, SoundCategory::Blocks, *pos)
            .await;
        return;
    };

    if let Some(dst_container) = find_container_at(world, front).await
        && !Arc::ptr_eq(&container, &dst_container)
    {
        let is_dst_crafter = world
            .get_block(&front)
            .await
            .is_ok_and(|b| b.name == "crafter");
        let leftover = {
            let mut dst_locked = dst_container.lock().await;
            insert_into_container(&mut **dst_locked, &output, is_dst_crafter.then_some(9))
        };
        world.update_comparators(&front).await;
        if leftover == 0 {
            world
                .play_block_sound(Sound::BlockCrafterCraft, SoundCategory::Blocks, *pos)
                .await;
            world.update_comparators(pos).await;
            return;
        }
        output.item_count = leftover;
    }

    spawn_ejected_item(world, *pos, dir, output).await;
    world
        .play_block_sound(Sound::BlockCrafterCraft, SoundCategory::Blocks, *pos)
        .await;
    world.update_comparators(pos).await;
}
