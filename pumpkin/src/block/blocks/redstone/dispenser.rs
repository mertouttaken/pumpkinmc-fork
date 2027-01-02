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

type Storage = Arc<tokio::sync::Mutex<Box<dyn Container>>>;

async fn find_container_at(world: &Arc<World>, pos: BlockPos) -> Option<Storage> {
    let block = world.get_block(&pos).await.ok()?;
    if !block.name.ends_with("shulker_box")
        && !matches!(
            block.name,
            "furnace"
                | "smoker"
                | "blast_furnace"
                | "chest"
                | "trapped_chest"
                | "barrel"
                | "hopper"
                | "dispenser"
                | "dropper"
                | "crafter"
        )
    {
        return None;
    }
    let id = world.ensure_storage(pos, &block).await?;
    let all = world.open_containers.read().await;
    all.get(&id)
        .filter(|v| v.is_location(pos) && v.get_block().is_some_and(|b| b.id == block.id))
        .map(|v| v.contents())
}

// A removed or split inventory must never receive items through an old Arc.
async fn lock_storage(
    world: &World,
    pos: BlockPos,
    storage: &Storage,
) -> Option<tokio::sync::OwnedMutexGuard<Box<dyn Container>>> {
    let all = world.open_containers.read().await;
    let current = world.get_block(&pos).await.ok()?;
    if all
        .by_pos_matching(pos, |v| {
            v.get_block().is_some_and(|b| b.id == current.id) && Arc::ptr_eq(&v.contents(), storage)
        })
        .is_none()
    {
        return None;
    }
    Some(storage.clone().lock_owned().await)
}

async fn sync_storage(world: &Arc<World>, pos: BlockPos) {
    let view = world
        .open_containers
        .read()
        .await
        .by_pos(pos)
        .map(|(id, v)| {
            (
                id,
                v.all_player_ids(),
                v.contents(),
                v.get_location(),
                v.second,
            )
        });
    if let Some((id, players, menu, first, second)) = view {
        for viewer in players {
            if let Some(player) = world.get_player_by_id(viewer).await
                && player.open_container.load() == Some(id)
            {
                player.sync_shared_menu(world, id, &menu).await;
            }
        }
        if let Some(other) = second.and_then(|last| if last == pos { first } else { Some(last) }) {
            world.update_comparators(&other).await;
        }
    }
    world.update_comparators(&pos).await;
}

async fn insert_at(
    world: &World,
    pos: BlockPos,
    dir: BlockDirection,
    dst: &Storage,
    stack: &ItemStack,
) -> u8 {
    let Ok(block) = world.get_block(&pos).await else {
        return stack.item_count;
    };
    if block.name.ends_with("shulker_box") && stack.item.registry_key.ends_with("shulker_box") {
        return stack.item_count;
    }
    let Some(mut menu) = lock_storage(world, pos, dst).await else {
        return stack.item_count;
    };
    let limit = match *menu.window_type() {
        WindowType::Crafter3x3 => Some(9),
        WindowType::Furnace if dir == BlockDirection::Down => Some(1),
        WindowType::Furnace => {
            let slots = menu.all_slots();
            if dir == BlockDirection::Up
                || !crate::block::blocks::furnace::accepts_side(stack, slots[1].is_none())
            {
                return stack.item_count;
            }
            if stack.item.id == Item::BUCKET.id && stack.item_count > 0 {
                *slots[1] = Some(ItemStack {
                    item_count: 1,
                    ..stack.clone()
                });
                return stack.item_count - 1;
            }
            let mut remaining = stack.clone();
            crate::net::recipes::move_into(std::slice::from_mut(slots[1]), &mut remaining);
            return remaining.item_count;
        }
        _ => None,
    };
    insert_into_container(&mut **menu, stack, limit)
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
    let disabled = dst.disabled_slots();
    let mut slots = dst.all_slots();
    let limit = max_slots.map_or(slots.len(), |n| n.min(slots.len()));

    // First pass: merge into existing matching stacks.
    for (i, slot) in slots.iter_mut().take(limit).enumerate() {
        if i < 9 && disabled & (1 << i) != 0 {
            continue;
        }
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
    for (i, slot) in slots.iter_mut().take(limit).enumerate() {
        if i < 9 && disabled & (1 << i) != 0 {
            continue;
        }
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

pub(crate) async fn spawn_ejected_item(
    world: &Arc<World>,
    origin: BlockPos,
    dir: BlockDirection,
    stack: ItemStack,
) -> bool {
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
    if !world.spawn_entity(item_entity.clone()).await {
        return false;
    }
    item_entity.send_meta_packet().await;
    true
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

    if world.devices.pending.blocked(*pos) {
        return;
    }
    // Reservoir sampling across the 9 slots: O(9), zero heap allocation.
    let chosen: Option<(usize, ItemStack)> = {
        let Some(mut locked) = lock_storage(world, *pos, &container).await else {
            return;
        };
        let mut slots = locked.all_slots();
        let mut selected: Option<usize> = None;
        let mut seen = 0u32;
        for (i, slot) in slots.iter().take(9).enumerate() {
            if slot.as_ref().is_some_and(|s| s.item_count > 0) {
                seen += 1;
                if rand::random::<u32>() % seen == 0 {
                    selected = Some(i);
                }
            }
        }
        selected.and_then(|i| {
            let stack = slots[i].as_mut()?;
            let mut one = stack.clone();
            one.item_count = 1;
            stack.item_count -= 1;
            if stack.item_count == 0 {
                *slots[i] = None;
            }
            Some((i, one))
        })
    };

    let Some((slot_idx, chosen_stack)) = chosen else {
        world
            .play_block_sound(Sound::BlockDispenserFail, SoundCategory::Blocks, *pos)
            .await;
        return;
    };

    if is_dropper {
        if let Some(dst) = find_container_at(world, front).await {
            let inserted = !Arc::ptr_eq(&container, &dst)
                && insert_at(world, front, dir, &dst, &chosen_stack).await == 0;
            if !inserted {
                return_item(world, *pos, dir, &container, slot_idx, chosen_stack).await;
                sync_storage(world, *pos).await;
                return;
            }
            sync_storage(world, front).await;
        } else {
            if !spawn_ejected_item(world, *pos, dir, chosen_stack.clone()).await {
                return_item(world, *pos, dir, &container, slot_idx, chosen_stack).await;
                world
                    .play_block_sound(Sound::BlockDispenserFail, SoundCategory::Blocks, *pos)
                    .await;
                sync_storage(world, *pos).await;
                return;
            }
        }
        world
            .play_block_sound(Sound::BlockDispenserDispense, SoundCategory::Blocks, *pos)
            .await;
        sync_storage(world, *pos).await;
        return;
    }

    // Dispenser special item behaviors before default item ejection.
    let allow_tnt_fluids = pumpkin_config::advanced_config()
        .redstone
        .dispenser_tnt_and_fluids;
    if let Some(launched) = crate::entity::shots::dispense(world, *pos, dir, &chosen_stack).await {
        if !launched {
            return_item(world, *pos, dir, &container, slot_idx, chosen_stack).await;
            world
                .play_block_sound(Sound::BlockDispenserFail, SoundCategory::Blocks, *pos)
                .await;
        }
        sync_storage(world, *pos).await;
        return;
    }
    let key = chosen_stack.item.registry_key;
    if let Some((success, remainder)) =
        special(world, front, dir, &chosen_stack, allow_tnt_fluids).await
    {
        if let Some(item) = remainder {
            return_item(world, *pos, dir, &container, slot_idx, item).await;
        }
        world
            .play_block_sound(
                if success {
                    Sound::BlockDispenserDispense
                } else {
                    Sound::BlockDispenserFail
                },
                SoundCategory::Blocks,
                *pos,
            )
            .await;
        sync_storage(world, *pos).await;
        return;
    }
    match key {
        "tnt" if allow_tnt_fluids => {
            let spawn_pos = Vector3::new(
                f64::from(front.0.x) + 0.5,
                f64::from(front.0.y),
                f64::from(front.0.z) + 0.5,
            );
            let entity = world.create_entity(spawn_pos, EntityType::TNT);
            let tnt = Arc::new(TNTEntity::new(entity, 4.0, 80));
            if !world.spawn_entity(tnt.clone()).await {
                return_item(world, *pos, dir, &container, slot_idx, chosen_stack).await;
                world
                    .play_block_sound(Sound::BlockDispenserFail, SoundCategory::Blocks, *pos)
                    .await;
                sync_storage(world, *pos).await;
                return;
            }
            tnt.send_meta_packet().await;
            world
                .play_block_sound(Sound::EntityTntPrimed, SoundCategory::Blocks, front)
                .await;
            sync_storage(world, *pos).await;
            return;
        }
        "water_bucket" | "lava_bucket" if allow_tnt_fluids => {
            if let Ok(target) = world.get_block_state(&front).await
                && (target.air || target.replaceable)
            {
                let fluid_block = if key == "water_bucket" {
                    Block::WATER
                } else {
                    Block::LAVA
                };
                if !world
                    .replace_block_state(
                        &front,
                        target.id,
                        fluid_block.default_state_id,
                        BlockFlags::NOTIFY_ALL,
                    )
                    .await
                {
                    return_item(world, *pos, dir, &container, slot_idx, chosen_stack).await;
                    sync_storage(world, *pos).await;
                    return;
                }
                let empty_bucket = ItemStack::new(1, Item::BUCKET);
                return_item(world, *pos, dir, &container, slot_idx, empty_bucket).await;
                world
                    .play_block_sound(Sound::BlockDispenserDispense, SoundCategory::Blocks, *pos)
                    .await;
                sync_storage(world, *pos).await;
                return;
            }
        }
        "bucket" if allow_tnt_fluids => {
            if let Ok((fb, fs)) = world.get_block_and_block_state(&front).await
                && (fb.name == "powder_snow"
                    || (matches!(fb.name, "water" | "lava") && prop(&fb, fs.id, "level") == "0"))
            {
                let filled = if fb.name == "powder_snow" {
                    ItemStack::new(1, Item::POWDER_SNOW_BUCKET)
                } else if fb.name == "water" {
                    ItemStack::new(1, Item::WATER_BUCKET)
                } else {
                    ItemStack::new(1, Item::LAVA_BUCKET)
                };
                if !world
                    .replace_block_state(
                        &front,
                        fs.id,
                        Block::AIR.default_state_id,
                        BlockFlags::NOTIFY_ALL,
                    )
                    .await
                {
                    return_item(world, *pos, dir, &container, slot_idx, chosen_stack).await;
                    sync_storage(world, *pos).await;
                    return;
                }
                return_item(world, *pos, dir, &container, slot_idx, filled).await;
                world
                    .play_block_sound(Sound::BlockDispenserDispense, SoundCategory::Blocks, *pos)
                    .await;
                sync_storage(world, *pos).await;
                return;
            }
        }
        "bone_meal" => {
            let used = try_bonemeal_block(world, &front).await;
            if !used {
                return_item(world, *pos, dir, &container, slot_idx, chosen_stack).await;
            }
            world
                .play_block_sound(
                    if used {
                        Sound::BlockDispenserDispense
                    } else {
                        Sound::BlockDispenserFail
                    },
                    SoundCategory::Blocks,
                    *pos,
                )
                .await;
            sync_storage(world, *pos).await;
            return;
        }
        "flint_and_steel" if allow_tnt_fluids => {
            let mut used = false;
            if let Ok((fb, fs)) = world.get_block_and_block_state(&front).await {
                if fb.id == Block::TNT.id {
                    used = TNTBlock::prime(world, &front).await;
                } else if (fb.name.ends_with("campfire")
                    || fb.name.ends_with("candle")
                    || fb.name.ends_with("candle_cake"))
                    && prop(&fb, fs.id, "lit") == "false"
                    && prop(&fb, fs.id, "waterlogged") != "true"
                {
                    used = world
                        .replace_block_state(
                            &front,
                            fs.id,
                            crate::block::fixtures::state(&fb, fs.id, &[("lit", "true")]),
                            BlockFlags::NOTIFY_ALL,
                        )
                        .await;
                } else if fs.air
                    && world
                        .get_block_state(&front.down())
                        .await
                        .is_ok_and(|s| s.is_solid)
                {
                    used = world
                        .replace_block_state(
                            &front,
                            fs.id,
                            Block::FIRE.default_state_id,
                            BlockFlags::NOTIFY_ALL,
                        )
                        .await;
                }
            }
            if let Some(tool) = wear_tool(&chosen_stack, used) {
                return_item(world, *pos, dir, &container, slot_idx, tool).await;
            }
            world
                .play_block_sound(
                    if used {
                        Sound::BlockDispenserDispense
                    } else {
                        Sound::BlockDispenserFail
                    },
                    SoundCategory::Blocks,
                    *pos,
                )
                .await;
            sync_storage(world, *pos).await;
            return;
        }
        _ => {}
    }

    // Default dispenser behavior: eject 1 item in facing direction.
    let mut single = chosen_stack;
    single.item_count = 1;
    if !spawn_ejected_item(world, *pos, dir, single.clone()).await {
        return_item(world, *pos, dir, &container, slot_idx, single).await;
        world
            .play_block_sound(Sound::BlockDispenserFail, SoundCategory::Blocks, *pos)
            .await;
        sync_storage(world, *pos).await;
        return;
    }
    world
        .play_block_sound(Sound::BlockDispenserDispense, SoundCategory::Blocks, *pos)
        .await;
    sync_storage(world, *pos).await;
}

async fn return_item(
    world: &Arc<World>,
    pos: BlockPos,
    dir: BlockDirection,
    container: &Storage,
    slot: usize,
    item: ItemStack,
) {
    if let Some(mut menu) = lock_storage(world, pos, container).await {
        if let Some(target) = menu.all_slots().get_mut(slot) {
            if let Some(stack) = target.as_mut() {
                if *stack == item && stack.item_count < stack.item.components.max_stack_size {
                    stack.item_count += 1;
                    return;
                }
            } else {
                **target = Some(item);
                return;
            }
        }
        if insert_into_container(&mut **menu, &item, Some(9)) == 0 {
            return;
        }
    }
    eject_or_defer(world, pos, dir, item).await;
}

async fn eject_or_defer(world: &Arc<World>, pos: BlockPos, dir: BlockDirection, item: ItemStack) {
    if !spawn_ejected_item(world, pos, dir, item.clone()).await {
        world.devices.pending.push(pos, dir, &item);
    }
}

// The reserved head is the final piece. Validate the entire shape before
// consuming anything and compare every state again when removing it.
async fn construct(w: &Arc<World>, head: BlockPos, wither: bool) -> Option<bool> {
    if wither && matches!(w.current_difficulty(), pumpkin_util::Difficulty::Peaceful) {
        return None;
    }
    let body = head.down();
    let base = body.down();
    if !wither
        && w.get_block(&body).await.ok()?.name == "snow_block"
        && w.get_block(&base).await.ok()?.name == "snow_block"
    {
        return assemble(
            w,
            head,
            base,
            EntityType::SNOW_GOLEM,
            &[(base, "snow_block"), (body, "snow_block")],
        )
        .await;
    }
    for (dx, dz) in [(1, 0), (0, 1)] {
        for offset in -1..=1 {
            if !wither && offset != 0 {
                continue;
            }
            let at = |i: i32| head.offset(Vector3::new((i + offset) * dx, 0, (i + offset) * dz));
            let target = at(0).down().down();
            let material = if wither { "soul_sand" } else { "iron_block" };
            let mut parts = vec![(target, material)];
            for i in -1..=1 {
                parts.push((at(i).down(), material));
                if wither && at(i) != head {
                    parts.push((at(i), "wither_skeleton_skull"));
                }
            }
            if !w
                .get_block_state(&at(-1).down().down())
                .await
                .is_ok_and(|s| s.air)
                || !w
                    .get_block_state(&at(1).down().down())
                    .await
                    .is_ok_and(|s| s.air)
            {
                continue;
            }
            if !wither
                && (!w.get_block_state(&at(-1)).await.is_ok_and(|s| s.air)
                    || !w.get_block_state(&at(1)).await.is_ok_and(|s| s.air))
            {
                continue;
            }
            let kind = if wither {
                EntityType::WITHER
            } else {
                EntityType::IRON_GOLEM
            };
            if let Some(created) = assemble(w, head, target, kind, &parts).await {
                return Some(created);
            }
        }
    }
    None
}
// None means the shape did not match. A matched but rejected spawn must refund the head.
async fn assemble(
    w: &Arc<World>,
    head: BlockPos,
    base: BlockPos,
    kind: EntityType,
    parts: &[(BlockPos, &str)],
) -> Option<bool> {
    let mut plan = Vec::new();
    for &(pos, expected) in parts {
        let Ok((b, s)) = w.get_block_and_block_state(&pos).await else {
            return None;
        };
        if b.name != expected && !(expected == "soul_sand" && b.name == "soul_soil") {
            return None;
        }
        plan.push((pos, s.id, b.item_id));
    }
    let flags = BlockFlags::NOTIFY_LISTENERS | BlockFlags::FORCE_STATE | BlockFlags::SKIP_DROPS;
    let air = Block::AIR.default_state_id;
    let mut removed = Vec::new();
    for &(pos, id, item) in &plan {
        if !w.get_block_state(&head).await.is_ok_and(|s| s.air)
            || !w.replace_block_state(&pos, id, air, flags).await
        {
            break;
        }
        removed.push((pos, id, item));
    }
    let admitted = removed.len() == plan.len()
        && w.get_block_state(&head).await.is_ok_and(|s| s.air)
        && w.spawn_entity(
            crate::entity::mob::from_type(kind, base.to_f64().add_raw(0., 0.05, 0.), w).await,
        )
        .await;
    if !admitted {
        // Only restore parts removed by this attempt. Never replace a concurrent edit.
        for (at, old, key) in removed.into_iter().rev() {
            if !w.replace_block_state(&at, air, old, flags).await
                && let Some(item) = Item::from_id(key)
            {
                eject_or_defer(w, at, BlockDirection::Up, ItemStack::new(1, item)).await;
            }
        }
        return Some(false);
    }
    for (pos, _, _) in plan {
        w.update_neighbors(&pos, None).await;
    }
    for player in w.nearby_player_list(base.to_f64(), 5.).await {
        player
            .advancement_event("summoned_entity", kind.resource_name)
            .await;
    }
    Some(true)
}

fn wear_tool(stack: &ItemStack, used: bool) -> Option<ItemStack> {
    let mut tool = stack.clone();
    if used && let Some(max) = crate::entity::survival::durability_limit(&tool) {
        let level = crate::entity::enchanting::level(&tool, "unbreaking");
        if rand::random::<u16>() % (u16::from(level) + 1) == 0 {
            let damage = crate::entity::survival::get_item_damage(&tool).saturating_add(1);
            if damage >= max {
                return None;
            }
            crate::entity::survival::set_item_damage(&mut tool, damage);
        }
    }
    Some(tool)
}

// None delegates to normal ejection. A handled action owns exactly one reserved item.
async fn special(
    w: &Arc<World>,
    p: BlockPos,
    dir: BlockDirection,
    s: &ItemStack,
    fluids: bool,
) -> Option<(bool, Option<ItemStack>)> {
    use crate::entity::{mob, riding};
    use pumpkin_inventory::player::{SLOT_BOOT, SLOT_CHEST, SLOT_HELM, SLOT_LEG};
    use pumpkin_protocol::client::play::{EquipmentSlot, MetaDataType, Metadata};
    let name = s.item.registry_key;
    let fail = Some((false, Some(s.clone())));
    let center = Vector3::new(
        f64::from(p.0.x) + 0.5,
        f64::from(p.0.y),
        f64::from(p.0.z) + 0.5,
    );
    let bounds = pumpkin_util::math::boundingbox::BoundingBox::from_block(&p);
    if matches!(name, "carved_pumpkin" | "wither_skeleton_skull")
        && s.patch.added.is_empty()
        && w.get_block_state(&p).await.is_ok_and(|state| state.air)
        && let Some(created) = construct(w, p, name == "wither_skeleton_skull").await
    {
        return if created { Some((true, None)) } else { fail };
    }
    let slot = if name.ends_with("_helmet")
        || name.ends_with("_head")
        || name.ends_with("_skull")
        || name == "carved_pumpkin"
    {
        Some((SLOT_HELM, EquipmentSlot::Head))
    } else if name.ends_with("_chestplate") || name == "elytra" {
        Some((SLOT_CHEST, EquipmentSlot::Chest))
    } else if name.ends_with("_leggings") {
        Some((SLOT_LEG, EquipmentSlot::Legs))
    } else if name.ends_with("_boots") {
        Some((SLOT_BOOT, EquipmentSlot::Feet))
    } else {
        None
    };
    if let Some((index, equipment)) = slot {
        for player in w.nearby_player_list(center, 3.).await {
            if player.gamemode.load() == pumpkin_util::GameMode::Spectator
                || player.living_entity.health.load() <= 0.
                || !player
                    .living_entity
                    .entity
                    .bounding_box
                    .load()
                    .intersects(&bounds)
            {
                continue;
            }
            let mut inv = player.inventory.lock().await;
            if let Ok(dest) = inv.get_slot(index)
                && dest.is_none()
            {
                *dest = Some(s.clone());
                inv.increment_state_id();
                player.sync_inventory_slot(&mut inv, index).await;
                drop(inv);
                player
                    .living_entity
                    .send_equipment_changes(&[(equipment, s.clone())])
                    .await;
                return Some((true, None));
            }
        }
    }
    if matches!(name, "shears" | "saddle" | "wolf_armor" | "chest")
        || name.ends_with("_horse_armor")
        || slot.is_some()
    {
        let targets: Vec<_> = w
            .entities
            .read()
            .await
            .values()
            .filter(|t| t.get_entity().bounding_box.load().intersects(&bounds))
            .cloned()
            .collect();
        for t in targets {
            let Some(m) = t.mob() else { continue };
            if m.living_entity.health.load() <= 0. {
                continue;
            }
            let e = t.get_entity();
            let kind = e.entity_type.resource_name;
            let mut a = m.animal.lock().await;
            // Recheck after waiting on the animal. Removal, death or movement can win the race.
            if m.living_entity.health.load() <= 0.
                || !e.bounding_box.load().intersects(&bounds)
                || !w
                    .entities
                    .read()
                    .await
                    .get(&e.entity_uuid)
                    .is_some_and(|live| Arc::ptr_eq(live, &t))
            {
                continue;
            }
            if name == "wolf_armor"
                && kind == "wolf"
                && a.owner.is_some()
                && a.age >= 0
                && a.gear[4].is_none()
            {
                a.gear[4] = Some(s.clone());
                m.sync_wolf_armor(&a).await;
                return Some((true, None));
            }
            if name == "chest"
                && (matches!(kind, "donkey" | "mule") || crate::entity::animals::llama(kind))
                && a.owner.is_some()
                && a.age >= 0
                && !a.chest
                && a.gear[1].is_none()
            {
                let mut ride = m.ride.lock().await;
                let old = ride.menu_for(e, false);
                // Do not detach a live horse/llama inventory from its viewers.
                if w.open_containers
                    .read()
                    .await
                    .values()
                    .any(|view| Arc::ptr_eq(&view.contents(), &old))
                {
                    return fail;
                }
                let is_llama = crate::entity::animals::llama(kind);
                let cols = if is_llama {
                    crate::entity::animals::llama_columns(e)
                } else {
                    5
                };
                let mut expanded = if is_llama {
                    pumpkin_inventory::HorseMenu::llama(cols)
                } else {
                    pumpkin_inventory::HorseMenu::new(false, true)
                };
                let mut previous = old.lock().await;
                if !is_llama && previous.all_slots_ref()[1].is_some() {
                    return fail;
                }
                if is_llama {
                    *expanded.all_slots()[1] = previous.all_slots()[1].take();
                } else {
                    *expanded.all_slots()[0] = previous.all_slots()[0].take();
                }
                ride.storage = Some(Arc::new(tokio::sync::Mutex::new(Box::new(expanded))));
                a.gear[1] = Some(s.clone());
                a.chest = true;
                drop(previous);
                drop(ride);
                drop(a);
                if is_llama {
                    e.send_meta_data(&[Metadata::new(18, MetaDataType::Boolean, true)])
                        .await;
                    e.send_meta_data(&[Metadata::new(
                        19,
                        MetaDataType::Integer,
                        pumpkin_protocol::codec::var_int::VarInt(i32::from(cols)),
                    )])
                    .await;
                    e.play_sound(Sound::EntityLlamaChest).await;
                } else {
                    e.send_meta_data(&[Metadata::new(18, MetaDataType::Boolean, true)])
                        .await;
                }
                return Some((true, None));
            }
            if name == "saddle"
                && crate::entity::animals::steerable(kind)
                && a.age >= 0
                && !a.saddle
            {
                a.saddle = true;
                drop(a);
                let meta_index = if kind == "pig" { 17 } else { 19 };
                e.send_meta_data(&[Metadata::new(meta_index, MetaDataType::Boolean, true)])
                    .await;
                e.play_sound(if kind == "pig" {
                    Sound::EntityPigSaddle
                } else {
                    Sound::EntityStriderSaddle
                })
                .await;
                return Some((true, None));
            }
            if name == "shears" && kind == "sheep" && a.age >= 0 && a.sheared == 0 {
                a.sheared = 400;
                drop(a);
                e.send_meta_data(&[Metadata::new(17, MetaDataType::Byte, 16i8 | e.wool_color())])
                    .await;
                e.play_sound(Sound::EntitySheepShear).await;
                crate::block::drop_stack(
                    w,
                    &p,
                    ItemStack::new(1 + rand::random::<u8>() % 3, e.wool()),
                )
                .await;
                return Some((true, wear_tool(s, true)));
            }
            if a.age >= 0
                && a.owner.is_some()
                && crate::entity::animals::horse(kind)
                && (name == "saddle" || (kind == "horse" && name.ends_with("_horse_armor")))
            {
                let mut ride = m.ride.lock().await;
                let storage = ride.menu(kind, a.chest);
                if w.open_containers
                    .read()
                    .await
                    .values()
                    .any(|view| Arc::ptr_eq(&view.contents(), &storage))
                {
                    return fail;
                }
                let mut menu = storage.lock().await;
                let index = usize::from(name != "saddle");
                if let Some(dest) = menu.all_slots().get_mut(index)
                    && dest.is_none()
                {
                    **dest = Some(s.clone());
                    drop(menu);
                    if index == 0 {
                        a.saddle = true;
                        riding::horse_flags(e, &a).await;
                    } else {
                        ride.armor = Some(s.clone());
                        m.living_entity
                            .send_equipment_changes(&[(EquipmentSlot::Body, s.clone())])
                            .await;
                    }
                    return Some((true, None));
                }
            }
            if (kind == "armor_stand" || mob::accepts_armor(kind))
                && let Some((index, equipment)) = slot
                && !m
                    .natural_gear
                    .iter()
                    .any(|(slot, _)| *slot as usize == equipment as usize)
            {
                let gear = 2 + SLOT_BOOT - index;
                if a.gear[gear].is_none() {
                    a.gear[gear] = Some(s.clone());
                    drop(a);
                    m.living_entity
                        .send_equipment_changes(&[(equipment, s.clone())])
                        .await;
                    return Some((true, None));
                }
            }
        }
    }
    // Do not discard payloads that the target cannot restore.
    if ((name.ends_with("_bucket")
        && !name
            .strip_suffix("_bucket")
            .is_some_and(mob::spawn_data::aquatic))
        || name == "armor_stand"
        || riding::vehicle(name))
        && s.patch
            .added
            .iter()
            .any(|(key, _)| matches!(key, 47..=49 | 62))
    {
        return None;
    }
    if !matches!(
        name,
        "glass_bottle"
            | "shears"
            | "potion"
            | "powder_snow_bucket"
            | "cod_bucket"
            | "salmon_bucket"
            | "pufferfish_bucket"
            | "tropical_fish_bucket"
            | "axolotl_bucket"
            | "tadpole_bucket"
            | "armor_stand"
    ) && !name.ends_with("shulker_box")
        && !name.ends_with("_spawn_egg")
        && !riding::vehicle(name)
    {
        return None;
    }
    let custom_spawn = (name.ends_with("_spawn_egg")
        || name
            .strip_suffix("_bucket")
            .is_some_and(mob::spawn_data::aquatic))
        && s.patch
            .added
            .iter()
            .any(|(key, _)| matches!(key, 5 | 47..=49 | 62));
    if (name.ends_with("_spawn_egg")
        || name
            .strip_suffix("_bucket")
            .is_some_and(mob::spawn_data::aquatic))
        && (!(-64..320).contains(&p.0.y) || !w.worldborder.lock().await.contains_block(&p))
    {
        return fail;
    }
    let Ok((block, bs)) = w.get_block_and_block_state(&p).await else {
        return if custom_spawn { fail } else { None };
    };
    if matches!(name, "glass_bottle" | "shears")
        && matches!(block.name, "bee_nest" | "beehive")
        && prop(&block, bs.id, "honey_level") == "5"
    {
        if !w
            .replace_block_state(
                &p,
                bs.id,
                state(&block, bs.id, &[("honey_level", "0")]),
                BlockFlags::NOTIFY_ALL,
            )
            .await
        {
            return fail;
        }
        if name == "shears" {
            crate::block::drop_stack(w, &p, ItemStack::new(3, Item::HONEYCOMB)).await;
            return Some((true, wear_tool(s, true)));
        }
        return Some((true, Some(ItemStack::new(1, Item::HONEY_BOTTLE))));
    }
    if name == "shears" {
        return fail;
    }
    if name == "glass_bottle" && block.name == "water" {
        let mut water = ItemStack::new(1, Item::POTION);
        water.patch.added.push((41, vec![1, 0, 0, 0, 0]));
        return Some((true, Some(water)));
    }
    if name == "potion"
        && matches!(block.name, "dirt" | "coarse_dirt" | "rooted_dirt")
        && s.patch
            .added
            .iter()
            .any(|(id, data)| *id == 41 && data == &[1, 0, 0, 0, 0])
    {
        if !w
            .replace_block_state(
                &p,
                bs.id,
                Block::MUD.default_state_id,
                BlockFlags::NOTIFY_ALL,
            )
            .await
        {
            return fail;
        }
        return Some((true, Some(ItemStack::new(1, Item::GLASS_BOTTLE))));
    }
    if fluids
        && matches!(
            name,
            "powder_snow_bucket"
                | "cod_bucket"
                | "salmon_bucket"
                | "pufferfish_bucket"
                | "tropical_fish_bucket"
                | "axolotl_bucket"
                | "tadpole_bucket"
        )
        && (bs.air || bs.replaceable)
    {
        let placed = if name == "powder_snow_bucket" {
            w.replace_block_state(
                &p,
                bs.id,
                Block::POWDER_SNOW.default_state_id,
                BlockFlags::NOTIFY_ALL,
            )
            .await
        } else {
            let kind = EntityType::from_name(name.strip_suffix("_bucket")?)?;
            let Some(target) = mob::spawn_data::from_item(w, kind, center, s, true).await else {
                return fail;
            };
            w.place_aquatic_bucket(&p, bs.id, target).await
        };
        if !placed {
            return fail;
        }
        return Some((true, Some(ItemStack::new(1, Item::BUCKET))));
    }
    if name.ends_with("shulker_box")
        && s.patch.added.iter().all(|(key, _)| *key == 62)
        && (bs.air || bs.replaceable)
    {
        let items = if s.patch.added.is_empty() {
            Vec::new()
        } else {
            crate::net::workstations::unpack(s, 62, 27)?
        };
        if items
            .iter()
            .flatten()
            .any(|item| item.item.registry_key.ends_with("shulker_box"))
        {
            return None;
        }
        let b = pumpkin_world::block::registry::get_block(name)?;
        let next = state(
            &b,
            b.default_state_id,
            &[("facing", &format!("{dir:?}").to_lowercase())],
        );
        // Publish the inventory with the block before hopper or player access.
        let placed = if items.is_empty() {
            w.replace_block_state(&p, bs.id, next, BlockFlags::NOTIFY_ALL)
                .await
        } else {
            let mut contents = crate::block::interactive::Contents::default();
            contents.stage_slots(items);
            w.place_with_contents(&p, next, bs.id, contents).await
        };
        if !placed {
            return fail;
        }
        if w.ensure_storage(p, &b).await.is_some() {
            sync_storage(w, p).await;
        }
        return Some((true, None));
    }
    if let Some(mob_name) = name
        .strip_suffix("_spawn_egg")
        .or((name == "armor_stand").then_some(name))
        && bs.collision_shapes.is_empty()
    {
        let kind = EntityType::from_name(mob_name)?;
        let target = if name == "armor_stand" {
            mob::from_type(kind, center, w).await
        } else {
            let Some(target) = mob::spawn_data::from_item(w, kind, center, s, false).await else {
                return fail;
            };
            target
        };
        if !w.spawn_entity(target).await {
            return fail;
        }
        return Some((true, None));
    }
    if custom_spawn {
        return fail;
    }
    if riding::vehicle(name) {
        if !pumpkin_config::advanced_config().minecarts.enabled(name) {
            return fail;
        }
        let kind = EntityType::from_name(name)?;
        let below = w.get_block(&p.down()).await.ok()?;
        let y = if riding::boat(name) {
            if block.name == "water" {
                1.
            } else if bs.air && below.name == "water" {
                0.
            } else {
                return None;
            }
        } else if block.name.ends_with("rail") {
            0.0625
        } else if bs.air && below.name.ends_with("rail") {
            -0.9375
        } else {
            return None;
        };
        let pos = center.add_raw(0., y, 0.);
        if w.entities.read().await.values().any(|t| {
            riding::vehicle(t.get_entity().entity_type.resource_name)
                && t.get_entity().pos.load().squared_distance_to_vec(pos) < 0.81
        }) {
            return None;
        }
        let d = dir.to_offset().to_f64();
        if !riding::spawn_vehicle(w, kind, pos, (-d.x).atan2(d.z).to_degrees() as f32).await {
            return fail;
        }
        return Some((true, None));
    }
    None
}

async fn try_bonemeal_block(world: &Arc<World>, pos: &BlockPos) -> bool {
    let Some(plan) = crate::block::blocks::crops::bone_meal(world, *pos, None).await else {
        return false;
    };
    plan.apply(world, *pos).await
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
            .replace_block_state(
                pos,
                state.id,
                props.to_state_id(block),
                BlockFlags::NOTIFY_LISTENERS,
            )
            .await;
        world
            .play_block_sound(Sound::BlockCrafterFail, SoundCategory::Blocks, *pos)
            .await;
        return;
    };

    if world.devices.pending.blocked(*pos) {
        props.crafting = Boolean::False;
        world
            .replace_block_state(
                pos,
                state.id,
                props.to_state_id(block),
                BlockFlags::NOTIFY_LISTENERS,
            )
            .await;
        return;
    }
    let mut remainders = Vec::new();
    let crafted: Option<ItemStack> = {
        let Some(mut locked) = lock_storage(world, *pos, &container).await else {
            return;
        };
        let result = {
            let slots_ref = locked.all_slots_ref();
            let mut grid: [[Option<&ItemStack>; 3]; 3] = [[None; 3]; 3];
            for (i, slot) in slots_ref.iter().take(9).enumerate() {
                grid[i / 3][i % 3] = *slot;
            }
            pumpkin_inventory::crafting::check_if_matches_crafting(grid)
        };
        if let Some(mut output) = result {
            if pumpkin_inventory::crafting::is_map_extending(&output)
                && !world.finish_map(&mut output, "paper").await
            {
                None
            } else {
                let mut slots = locked.all_slots();
                let count = slots.len().min(9);
                pumpkin_inventory::crafting::consume_crafting_slots(
                    &mut slots[..count],
                    &mut remainders,
                );
                // Refresh preview output slot (index 9) if present.
                if slots.len() > 9 {
                    *slots[9] = None;
                }
                Some(output)
            }
        } else {
            None
        }
    };

    props.crafting = Boolean::False;
    world
        .replace_block_state(
            pos,
            state.id,
            props.to_state_id(block),
            BlockFlags::NOTIFY_LISTENERS,
        )
        .await;

    let Some(output) = crafted else {
        world
            .play_block_sound(Sound::BlockCrafterFail, SoundCategory::Blocks, *pos)
            .await;
        return;
    };

    let destination = find_container_at(world, front).await;
    for mut stack in std::iter::once(output).chain(remainders) {
        if let Some(dst) = &destination
            && !Arc::ptr_eq(&container, dst)
        {
            stack.item_count = insert_at(world, front, dir, dst, &stack).await;
        }
        if stack.item_count > 0 {
            eject_or_defer(world, *pos, dir, stack).await;
        }
    }
    if destination.is_some() {
        sync_storage(world, front).await;
    }
    world
        .play_block_sound(Sound::BlockCrafterCraft, SoundCategory::Blocks, *pos)
        .await;
    sync_storage(world, *pos).await;
}
