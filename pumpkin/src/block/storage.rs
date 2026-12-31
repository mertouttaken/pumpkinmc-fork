use super::{
    blocks::redstone::block_receives_redstone_power,
    fixtures::{dir, prop, state},
};
use crate::{
    entity::player::Player,
    server::Server,
    world::{BlockFlags, World},
};
use pumpkin_data::{
    block::Block,
    screen::WindowType,
    sound::{Sound, SoundCategory},
};
use pumpkin_inventory::{Chest, Container, Crafter, Dispenser, DoubleChest, Hopper, OpenContainer};
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::{block::BlockDirection as D, item::ItemStack};
use std::sync::Arc;

fn filled<C: Container + Default>(items: Vec<Option<ItemStack>>) -> C {
    let mut out = C::default();
    for (slot, item) in out.all_slots().iter_mut().zip(items) {
        **slot = item;
    }
    out
}
// Redstone, comparator and double-chest lookups can cross chunk borders.
// Suppress implicit loads for those nested reads, never for plugin callbacks.
tokio::task_local! { pub(crate) static HOPPER_READ: bool; }

#[derive(PartialEq)]
struct Transfer {
    source: usize,
    destination: usize,
    stack: ItemStack,
    // ItemStack equality intentionally excludes counts.
    source_count: u8,
    destination_count: u8,
    amount: u8,
}

fn plan_transfer(
    src: &dyn Container,
    dst: &dyn Container,
    from_top: bool,
    into_shulker: bool,
    limit: usize,
) -> Option<Transfer> {
    let furnace = src.furnace_state().is_some();
    let to_furnace = dst.furnace_state().is_some();
    let from_brewing = *src.window_type() == WindowType::BrewingStand;
    let to_brewing = *dst.window_type() == WindowType::BrewingStand;
    let sources = src.all_slots_ref();
    let targets = dst.all_slots_ref();
    let disabled = dst.disabled_slots();
    let len = if furnace {
        2
    } else if from_brewing {
        3
    } else if *src.window_type() == WindowType::Crafter3x3 {
        9
    } else {
        sources.len()
    };
    let end = if *dst.window_type() == WindowType::Crafter3x3 {
        9
    } else {
        targets.len()
    };
    for i in 0..len {
        let source = if furnace { 2 - i } else { i };
        let Some(item) = sources[source] else {
            continue;
        };
        if item.item_count == 0
            || (into_shulker && item.item.registry_key.ends_with("shulker_box"))
            || (furnace
                && source == 1
                && !matches!(item.item.registry_key, "bucket" | "water_bucket"))
        {
            continue;
        }
        for (destination, target) in targets.iter().copied().take(end).enumerate() {
            if destination < 9 && disabled & (1 << destination) != 0 {
                continue;
            }
            if to_furnace
                && (if from_top {
                    destination != 0
                } else {
                    destination != 1
                        || !super::blocks::furnace::accepts_side(item, target.is_none())
                })
            {
                continue;
            }
            if to_brewing
                && (if from_top {
                    destination != 3
                } else if item.item.registry_key == "blaze_powder" {
                    destination != 4
                } else {
                    destination > 2
                        || target.is_some()
                        || !matches!(
                            item.item.registry_key,
                            "potion" | "splash_potion" | "lingering_potion" | "glass_bottle"
                        )
                })
            {
                continue;
            }
            if target.is_some_and(|d| d != item) {
                continue;
            }
            let destination_count = target.map_or(0, |s| s.item_count);
            let max = if (to_furnace && destination == 1 && item.item.registry_key == "bucket")
                || (to_brewing && destination <= 2)
            {
                1
            } else {
                item.item.components.max_stack_size
            };
            let amount = usize::from(item.item_count.min(max.saturating_sub(destination_count)))
                .min(limit) as u8;
            if amount > 0 {
                return Some(Transfer {
                    source,
                    destination,
                    stack: item.clone(),
                    source_count: item.item_count,
                    destination_count,
                    amount,
                });
            }
        }
    }
    None
}

impl Transfer {
    // Called only while both menus remain locked after validating the plan.
    fn apply(self, src: &mut dyn Container, dst: &mut dyn Container, amount: u8) {
        let mut sources = src.all_slots();
        let targets = dst.all_slots();
        let slot = &mut sources[self.source];
        let Some(stack) = slot.as_mut() else { return };
        stack.item_count -= amount;
        if stack.item_count == 0 {
            **slot = None;
        }
        if let Some(existing) = targets[self.destination].as_mut() {
            existing.item_count += amount;
        } else {
            *targets[self.destination] = Some(ItemStack {
                item_count: amount,
                ..self.stack
            });
        }
    }
}

pub(crate) fn container_slot_limit(name: &str) -> Option<u8> {
    if name.ends_with("shulker_box") {
        return Some(27);
    }
    Some(match name {
        "chest" | "trapped_chest" | "barrel" => 27,
        "dispenser" | "dropper" | "crafter" => 9,
        "hopper" | "brewing_stand" => 5,
        "furnace" | "smoker" | "blast_furnace" => 3,
        _ => return None,
    })
}

impl World {
    pub(crate) async fn snapshot_storage_for_pick(
        &self,
        pos: BlockPos,
        b: &Block,
    ) -> Option<Vec<Option<ItemStack>>> {
        let limit = usize::from(container_slot_limit(b.name)?);
        let (storage, second_half) = {
            let all = self.open_containers.read().await;
            let (_, view) = all.by_pos_block(pos, b.id)?;
            (view.contents(), view.second == Some(pos))
        };
        let mut guard = storage.lock().await;
        let all_slots = guard.all_slots();
        let start = if second_half && all_slots.len() >= 54 {
            27
        } else {
            0
        };
        let end = (start + limit).min(all_slots.len());
        let items: Vec<Option<ItemStack>> = all_slots[start..end]
            .iter()
            .map(|slot| slot.as_ref().cloned())
            .collect();
        items.iter().any(Option::is_some).then_some(items)
    }

    pub async fn ensure_storage(self: &Arc<Self>, pos: BlockPos, b: &Block) -> Option<u64> {
        // Fast path under shared read lock so active hoppers avoid taking exclusive write locks.
        if let Some((id, _)) = self.open_containers.read().await.by_pos_block(pos, b.id) {
            if self.get_block(&pos).await.ok()?.id == b.id {
                return Some(id);
            }
            return None;
        }
        let mut all = self.open_containers.write().await;
        if self.get_block(&pos).await.ok()?.id != b.id {
            return None;
        }
        if let Some((id, _)) = all.by_pos_block(pos, b.id) {
            return Some(id);
        }
        let id = u64::from(
            self.container_id
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst),
        );
        // Hold the registry write lock until the populated menu is visible.
        let initial = || self.devices.take_initial_slots(pos, b.name);
        if b.name.ends_with("shulker_box") || b.name == "barrel" {
            all.insert(
                id,
                OpenContainer::restored(filled::<Chest>(initial()), pos, b.clone()),
            );
            return Some(id);
        }
        if matches!(b.name, "furnace" | "smoker" | "blast_furnace") {
            all.insert(
                id,
                OpenContainer::restored(
                    filled::<pumpkin_inventory::Furnace>(initial()),
                    pos,
                    b.clone(),
                ),
            );
            return Some(id);
        }
        if b.name == "hopper" {
            all.insert(
                id,
                OpenContainer::restored(filled::<Hopper>(initial()), pos, b.clone()),
            );
            return Some(id);
        }
        if matches!(b.name, "dispenser" | "dropper") {
            all.insert(
                id,
                OpenContainer::restored(filled::<Dispenser>(initial()), pos, b.clone()),
            );
            return Some(id);
        }
        if b.name == "crafter" {
            all.insert(
                id,
                OpenContainer::restored(filled::<Crafter>(initial()), pos, b.clone()),
            );
            return Some(id);
        }
        if b.name == "brewing_stand" {
            all.insert(
                id,
                OpenContainer::restored(
                    filled::<pumpkin_inventory::BrewingStand>(initial()),
                    pos,
                    b.clone(),
                ),
            );
            return Some(id);
        }
        let facing = prop(
            b,
            self.get_block_state_id(&pos)
                .await
                .unwrap_or(b.default_state_id),
            "facing",
        );
        let right = match facing.as_str() {
            "north" => D::East,
            "east" => D::South,
            "south" => D::West,
            _ => D::North,
        };
        let mut joined = None;
        for side in [right, right.opposite()] {
            let adjacent = pos.offset(side.to_offset());
            let Some((key, _)) = all.by_pos_matching(adjacent, |c| {
                c.second.is_none()
                    && c.get_block().is_some_and(|block| block.id == b.id)
                    && c.get_number_of_players() == 0
            }) else {
                continue;
            };
            let Ok((neighbor, previous)) = self.get_block_and_block_state(&adjacent).await else {
                continue;
            };
            if neighbor.id != b.id || prop(b, previous.id, "facing") != facing {
                continue;
            }
            let old = all.remove(&key).unwrap();
            let mut items = old.snapshot_slots().await;
            let mut placed = initial();
            placed.resize(27, None);
            let (first, last) = if side == right {
                items.splice(0..0, placed);
                (pos, adjacent)
            } else {
                items.extend(placed);
                (adjacent, pos)
            };
            let mut v = OpenContainer::restored(filled::<DoubleChest>(items), first, b.clone());
            v.second = Some(last);
            joined = Some((first, last, v));
            break;
        }
        if let Some((first, last, v)) = joined {
            all.insert(id, v);
            drop(all);
            for (p, kind) in [(first, "left"), (last, "right")] {
                if let Ok(previous) = self.get_block_state_id(&p).await {
                    self.set_block_state(
                        &p,
                        state(b, previous, &[("type", kind)]),
                        BlockFlags::NOTIFY_LISTENERS,
                    )
                    .await;
                }
            }
        } else {
            all.insert(
                id,
                OpenContainer::restored(filled::<Chest>(initial()), pos, b.clone()),
            );
        }
        Some(id)
    }
    pub async fn open_storage(
        self: &Arc<Self>,
        server: &Server,
        player: &Player,
        b: &Block,
        pos: BlockPos,
    ) {
        let Some(id) = self.ensure_storage(pos, b).await else {
            return;
        };
        let mut views = self.open_containers.write().await;
        let Some(view) = views.get_mut(&id) else {
            return;
        };
        let double = view.second.is_some();
        view.add_player(player.entity_id());
        player.open_container.store(Some(id));
        drop(views);
        let kind = if b.name.ends_with("shulker_box") {
            WindowType::ShulkerBox
        } else if b.name == "hopper" {
            WindowType::Hopper
        } else if double {
            WindowType::Generic9x6
        } else {
            WindowType::Generic9x3
        };
        player.open_container(server, kind).await;
        if b.name != "hopper" {
            self.play_block_sound(Sound::BlockChestOpen, SoundCategory::Blocks, pos)
                .await;
            self.broadcast_packet_all(&pumpkin_protocol::client::play::CBlockAction::new(
                pos,
                1,
                1,
                pumpkin_protocol::codec::var_int::VarInt(i32::from(b.id)),
            ))
            .await;
        }
        if b.name == "trapped_chest" {
            self.update_neighbors(&pos, None).await;
        }
    }
    pub async fn remove_storage(
        self: &Arc<Self>,
        pos: BlockPos,
        b: &Block,
        flags: BlockFlags,
        copied: Vec<(i32, Vec<u8>)>,
    ) {
        let mut all = self.open_containers.write().await;
        let Some((id, _)) = all.by_pos_block(pos, b.id) else {
            drop(all);
            if b.name.ends_with("shulker_box")
                && !flags.contains(BlockFlags::SKIP_DROPS)
                && let Some(item) = pumpkin_data::item::Item::from_registry_key(b.name)
            {
                let mut stack = ItemStack::new(1, item);
                for (key, data) in copied {
                    if !stack.patch.added.iter().any(|(k, _)| *k == key) {
                        stack.patch.added.push((key, data));
                    }
                }
                self.devices.pending.spill(self, pos, stack).await;
            }
            return;
        };
        let view = all.remove(&id).unwrap();
        let (mut items, cooking) = {
            let storage = view.contents();
            let mut menu = storage.lock().await;
            let cooking = menu.furnace_state();
            if cooking.is_some() {
                menu.set_furnace_state(Default::default());
            }
            let items = menu
                .all_slots()
                .into_vec()
                .into_iter()
                .map(|s| s.take())
                .collect::<Vec<_>>();
            (items, cooking)
        };
        if b.name == "crafter" {
            items.truncate(9); // The result is a preview, never inventory.
        }
        let mut reset = None;
        if let (Some(first), Some(last)) = (view.get_location(), view.second) {
            let mut other = items.split_off(27.min(items.len()));
            if pos == last {
                std::mem::swap(&mut items, &mut other);
            }
            let kept = if pos == first { last } else { first };
            all.insert(
                id,
                OpenContainer::restored(filled::<Chest>(other), kept, b.clone()),
            );
            reset = Some(kept);
        }
        drop(all);
        if let Some(p) = reset
            && let Ok(old) = self.get_block_state_id(&p).await
        {
            Box::pin(self.set_block_state(
                &p,
                state(b, old, &[("type", "single")]),
                BlockFlags::NOTIFY_LISTENERS,
            ))
            .await;
        }
        for viewer in view.all_player_ids() {
            if let Some(p) = self.get_player_by_id(viewer).await
                && p.open_container.load() == Some(id)
            {
                p.open_container.store(None);
                p.close_container().await;
                *p.bundle_selection.lock().unwrap_or_else(|e| e.into_inner()) = None;
                let carried = p.carried_item.lock().await.take();
                if let Some(item) = carried {
                    p.return_stack(item).await;
                }
                p.send_inventory().await;
                p.sync_cursor().await;
            }
        }
        if b.name.ends_with("shulker_box") {
            if (!flags.contains(BlockFlags::SKIP_DROPS) || items.iter().any(Option::is_some))
                && let Some(item) = pumpkin_data::item::Item::from_registry_key(b.name)
            {
                let mut stack = ItemStack::new(1, item);
                crate::net::workstations::pack(&mut stack, 62, &items);
                for (key, data) in copied {
                    if !stack.patch.added.iter().any(|(k, _)| *k == key) {
                        stack.patch.added.push((key, data));
                    }
                }
                self.devices.pending.spill(self, pos, stack).await;
            }
            return;
        }
        if let Some(state) = cooking
            && let Some(kind) = super::blocks::furnace::recipe_kind(b.name)
            && !flags.contains(BlockFlags::SKIP_DROPS)
            && self
                .gamerules
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .do_tile_drops
        {
            let xp = super::blocks::furnace::earned_xp(kind, &state);
            if xp > 0 {
                crate::entity::experience_orb::ExperienceOrbEntity::spawn(self, pos.to_f64(), xp)
                    .await;
            }
        }
        for item in items.into_iter().flatten() {
            self.devices.pending.spill(self, pos, item).await;
        }
    }
    pub async fn tick_hoppers(self: &Arc<Self>, limit: usize) {
        HOPPER_READ
            .scope(true, self.tick_loaded_hoppers(limit))
            .await;
    }

    fn hopper_active(&self, pos: BlockPos) -> bool {
        let key = pos.chunk_and_chunk_relative_position().0;
        self.level.is_chunk_watched(&key) && self.level.try_get_chunk(key).is_some()
    }

    async fn tick_loaded_hoppers(self: &Arc<Self>, limit: usize) {
        let notify = !pumpkin_config::advanced_config().hopper.disable_move_event
            && crate::plugin::listening::<crate::plugin::gameplay::InventoryMoveItemEvent>().await;
        let mut edges = std::collections::HashSet::new();
        let is_hopper_storage = |name: &str| {
            name.ends_with("shulker_box")
                || matches!(
                    name,
                    "chest"
                        | "trapped_chest"
                        | "hopper"
                        | "barrel"
                        | "dispenser"
                        | "dropper"
                        | "crafter"
                        | "furnace"
                        | "smoker"
                        | "blast_furnace"
                        | "brewing_stand"
                )
        };
        let positions: Vec<BlockPos> = {
            let all = self.open_containers.read().await;
            let mut positions = Vec::with_capacity(all.hoppers().len());
            for &id in all.hoppers() {
                if let Some(v) = all.get(&id)
                    && let Some(loc) = v.get_location()
                    && self.hopper_active(loc)
                {
                    positions.push(loc);
                }
            }
            positions
        };
        if positions.is_empty() {
            return;
        }
        let lookup_hopper_storage =
            |all: &crate::world::ContainerRegistry, p: BlockPos| -> Option<u64> {
                all.by_pos_matching(p, |v| {
                    v.get_block().is_some_and(|b| is_hopper_storage(b.name))
                })
                .map(|(id, _)| id)
            };
        for pos in positions {
            if !self.hopper_active(pos) {
                continue;
            }
            let Ok((block, s)) = self.get_block_and_block_state(&pos).await else {
                continue;
            };
            if block.name != "hopper" || block_receives_redstone_power(self, &pos).await {
                continue;
            }
            let output = pos.offset(dir(&prop(&block, s.id, "facing")).to_offset());
            for p in [output, pos.up()] {
                if !self.hopper_active(p) {
                    continue;
                }
                if lookup_hopper_storage(&*self.open_containers.read().await, p).is_some() {
                    continue;
                }
                if let Ok(target) = self.get_block(&p).await
                    && is_hopper_storage(target.name)
                {
                    let _ = self.ensure_storage(p, &target).await;
                }
            }
            for (from, to) in [(pos, output), (pos.up(), pos)] {
                if !self.hopper_active(from) || !self.hopper_active(to) {
                    continue;
                }
                let (a, b, left, right, into_shulker) = {
                    let all = self.open_containers.read().await;
                    let (Some(a), Some(b)) = (
                        lookup_hopper_storage(&all, from),
                        lookup_hopper_storage(&all, to),
                    ) else {
                        continue;
                    };
                    if a == b || !edges.insert((a, b)) {
                        continue;
                    }
                    let (Some(src), Some(dst)) = (all.get(&a), all.get(&b)) else {
                        continue;
                    };
                    if !src.is_location(from) || !dst.is_location(to) {
                        continue;
                    }
                    (
                        a,
                        b,
                        src.contents(),
                        dst.contents(),
                        dst.get_block()
                            .is_some_and(|b| b.name.ends_with("shulker_box")),
                    )
                };
                let mut remaining = limit;
                let mut updates = None;
                while remaining > 0 {
                    let Some(plan) = ({
                        let (Ok(source), Ok(destination)) = (left.try_lock(), right.try_lock())
                        else {
                            break;
                        };
                        plan_transfer(
                            &**source,
                            &**destination,
                            from == to.up(),
                            into_shulker,
                            remaining,
                        )
                    }) else {
                        break;
                    };
                    let mut amount = plan.amount;
                    if notify {
                        let ev = HOPPER_READ
                            .scope(
                                false,
                                crate::plugin::emit(
                                    crate::plugin::gameplay::InventoryMoveItemEvent {
                                        source: from,
                                        destination: to,
                                        item: plan.stack.clone(),
                                        amount: usize::from(amount),
                                        pushing: from == pos,
                                        cancelled: false,
                                    },
                                ),
                            )
                            .await;
                        if ev.cancelled || ev.amount == 0 || ev.item != plan.stack {
                            break;
                        }
                        amount = ev.amount.min(usize::from(amount)) as u8;
                    }
                    let all = self.open_containers.read().await;
                    let (Some(src), Some(dst)) = (all.get(&a), all.get(&b)) else {
                        break;
                    };
                    if !src.is_location(from)
                        || !dst.is_location(to)
                        || !Arc::ptr_eq(&src.contents(), &left)
                        || !Arc::ptr_eq(&dst.contents(), &right)
                        || !self.hopper_active(from)
                        || !self.hopper_active(to)
                    {
                        break;
                    }
                    let (Ok(mut source), Ok(mut destination)) = (left.try_lock(), right.try_lock())
                    else {
                        break;
                    };
                    if plan_transfer(
                        &**source,
                        &**destination,
                        from == to.up(),
                        into_shulker,
                        remaining,
                    )
                    .as_ref()
                        != Some(&plan)
                    {
                        break;
                    }
                    let reduced = amount < plan.amount;
                    plan.apply(&mut **source, &mut **destination, amount);
                    updates = Some([
                        (
                            a,
                            src.all_player_ids(),
                            left.clone(),
                            src.get_location(),
                            src.second,
                        ),
                        (
                            b,
                            dst.all_player_ids(),
                            right.clone(),
                            dst.get_location(),
                            dst.second,
                        ),
                    ]);
                    remaining -= usize::from(amount);
                    if reduced {
                        break;
                    }
                }
                let Some(updates) = updates else {
                    continue;
                };
                for (key, ids, menu, first, second) in updates {
                    for id in ids {
                        if let Some(p) = self.get_player_by_id(id).await
                            && p.open_container.load() == Some(key)
                        {
                            p.sync_shared_menu(self, key, &menu).await;
                        }
                    }
                    for at in first.into_iter().chain(second) {
                        self.update_comparators(&at).await;
                    }
                }
            }
        }
    }
}
