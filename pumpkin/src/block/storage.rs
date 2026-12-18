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
fn first_extractable(menu: &dyn Container) -> Option<&ItemStack> {
    let slots = menu.all_slots_ref();
    if menu.furnace_state().is_some() {
        return slots[2].or_else(|| {
            slots[1].filter(|s| matches!(s.item.registry_key, "bucket" | "water_bucket"))
        });
    }
    slots.into_vec().into_iter().flatten().next()
}

fn transfer(src: &mut dyn Container, dst: &mut dyn Container, from_top: bool) -> bool {
    let from_furnace = src.furnace_state().is_some();
    let to_furnace = dst.furnace_state().is_some();
    let dst_limit = if *dst.window_type() == WindowType::Crafter3x3 {
        9
    } else {
        usize::MAX
    };
    let src_limit = if *src.window_type() == WindowType::Crafter3x3 {
        9
    } else {
        usize::MAX
    };
    let disabled = dst.disabled_slots();
    let mut targets = dst.all_slots();
    let mut sources = src.all_slots();
    if from_furnace {
        // The bottom face exposes the output before any bucket remainder.
        sources.swap(0, 2);
    }
    for (source_index, s) in sources.iter_mut().take(src_limit).enumerate() {
        let Some(item) = s.as_mut() else {
            continue;
        };
        if item.item_count == 0
            || (from_furnace
                && (source_index == 2
                    || (source_index == 1
                        && !matches!(item.item.registry_key, "bucket" | "water_bucket"))))
        {
            continue;
        }
        for (index, t) in targets.iter_mut().take(dst_limit).enumerate() {
            if to_furnace {
                if from_top {
                    if index != 0 {
                        continue;
                    }
                } else if index != 1 || !super::blocks::furnace::accepts_side(item, t.is_none()) {
                    continue;
                }
            }
            if index < 9 && disabled & (1 << index) != 0 {
                continue;
            }
            if let Some(d) = t.as_mut() {
                if d != item || d.item_count >= d.item.components.max_stack_size {
                    continue;
                }
                d.item_count += 1;
            } else {
                let mut one = item.clone();
                one.item_count = 1;
                **t = Some(one);
            }
            item.item_count -= 1;
            if item.item_count == 0 {
                **s = None;
            }
            return true;
        }
    }
    false
}
impl World {
    pub async fn ensure_storage(self: &Arc<Self>, pos: BlockPos, b: &Block) -> Option<u64> {
        let mut all = self.open_containers.write().await;
        if self.get_block(&pos).await.ok()?.id != b.id {
            return None;
        }
        if let Some((&id, _)) = all
            .iter()
            .find(|(_, c)| c.is_location(pos) && c.get_block().is_some_and(|t| t.id == b.id))
        {
            return Some(id);
        }
        let id = u64::from(
            self.container_id
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst),
        );
        if b.name.ends_with("shulker_box") || b.name == "barrel" {
            all.insert(
                id,
                OpenContainer::restored(Chest::default(), pos, b.clone()),
            );
            return Some(id);
        }
        if matches!(b.name, "furnace" | "smoker" | "blast_furnace") {
            all.insert(
                id,
                OpenContainer::restored(pumpkin_inventory::Furnace::default(), pos, b.clone()),
            );
            return Some(id);
        }
        if b.name == "hopper" {
            all.insert(
                id,
                OpenContainer::restored(Hopper::default(), pos, b.clone()),
            );
            return Some(id);
        }
        if matches!(b.name, "dispenser" | "dropper") {
            all.insert(
                id,
                OpenContainer::restored(Dispenser::default(), pos, b.clone()),
            );
            return Some(id);
        }
        if b.name == "crafter" {
            all.insert(
                id,
                OpenContainer::restored(Crafter::default(), pos, b.clone()),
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
            let Some((&key, _)) = all.iter().find(|(_, c)| {
                c.second.is_none()
                    && c.is_location(adjacent)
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
            let (first, last) = if side == right {
                items.splice(0..0, vec![None; 27]);
                (pos, adjacent)
            } else {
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
                OpenContainer::restored(Chest::default(), pos, b.clone()),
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
    pub async fn remove_storage(self: &Arc<Self>, pos: BlockPos, b: &Block, flags: BlockFlags) {
        let mut all = self.open_containers.write().await;
        let Some((&id, _)) = all.iter().find(|(_, v)| {
            v.is_location(pos) && v.get_block().is_some_and(|block| block.id == b.id)
        }) else {
            drop(all);
            if b.name.ends_with("shulker_box")
                && !flags.contains(BlockFlags::SKIP_DROPS)
                && let Some(item) = pumpkin_data::item::Item::from_registry_key(b.name)
            {
                super::drop_stack(self, &pos, ItemStack::new(1, item)).await;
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
            }
        }
        if b.name.ends_with("shulker_box") {
            if (!flags.contains(BlockFlags::SKIP_DROPS) || items.iter().any(Option::is_some))
                && let Some(item) = pumpkin_data::item::Item::from_registry_key(b.name)
            {
                let mut stack = ItemStack::new(1, item);
                crate::net::workstations::pack(&mut stack, 62, &items);
                super::drop_stack(self, &pos, stack).await;
            }
            return;
        }
        if let Some(state) = cooking
            && let Some(kind) = super::blocks::furnace::recipe_kind(b.name)
            && !flags.contains(BlockFlags::SKIP_DROPS)
        {
            let xp = super::blocks::furnace::earned_xp(kind, &state);
            if xp > 0 {
                crate::entity::experience_orb::ExperienceOrbEntity::spawn(self, pos.to_f64(), xp)
                    .await;
            }
        }
        for item in items.into_iter().flatten() {
            super::drop_stack(self, &pos, item).await;
        }
    }
    pub async fn tick_hoppers(self: &Arc<Self>, limit: usize) {
        let mut edges = std::collections::HashSet::new();
        let positions: Vec<_> = self
            .open_containers
            .read()
            .await
            .values()
            .filter(|v| v.get_block().is_some_and(|b| b.name == "hopper"))
            .filter_map(OpenContainer::get_location)
            .collect();
        for pos in positions {
            let Ok((block, s)) = self.get_block_and_block_state(&pos).await else {
                continue;
            };
            if block.name != "hopper" || block_receives_redstone_power(self, &pos).await {
                continue;
            }
            let output = pos.offset(dir(&prop(&block, s.id, "facing")).to_offset());
            for p in [output, pos.up()] {
                if let Ok(target) = self.get_block(&p).await
                    && matches!(
                        target.name,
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
                    )
                {
                    self.ensure_storage(p, &target).await;
                }
            }
            for (from, to) in [(pos, output), (pos.up(), pos)] {
                let all = self.open_containers.read().await;
                let find = |p| {
                    all.iter().find(|(_, c)| {
                        c.is_location(p)
                            && c.get_block().is_some_and(|b| {
                                matches!(
                                    b.name,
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
                                )
                            })
                    })
                };
                let (Some((&a, src)), Some((&b, dst))) = (find(from), find(to)) else {
                    continue;
                };
                if a == b || !edges.insert((a, b)) {
                    continue;
                }
                let left = src.contents();
                let right = dst.contents();
                let mut count = limit;
                if !pumpkin_config::advanced_config().hopper.disable_move_event
                    && crate::plugin::listening::<crate::plugin::gameplay::InventoryMoveItemEvent>()
                        .await
                {
                    let first = left
                        .try_lock()
                        .ok()
                        .and_then(|menu| first_extractable(&**menu).cloned());
                    let Some(item) = first else {
                        continue;
                    };
                    drop(all);
                    let ev = crate::plugin::emit(crate::plugin::gameplay::InventoryMoveItemEvent {
                        source: from,
                        destination: to,
                        item: item.clone(),
                        amount: limit.min(usize::from(item.item_count)),
                        pushing: from == pos,
                        cancelled: false,
                    })
                    .await;
                    if ev.cancelled {
                        continue;
                    }
                    count = ev.amount.min(limit).min(usize::from(item.item_count));
                    let Some(guard) = left.try_lock().ok() else {
                        continue;
                    };
                    if first_extractable(&**guard) != Some(&item) {
                        continue;
                    }
                } else {
                    drop(all);
                }
                let all = self.open_containers.read().await;
                let (Some(src), Some(dst)) = (all.get(&a), all.get(&b)) else {
                    continue;
                };
                if !Arc::ptr_eq(&src.contents(), &left) || !Arc::ptr_eq(&dst.contents(), &right) {
                    continue;
                }
                let (Ok(mut source), Ok(mut destination)) = (left.try_lock(), right.try_lock())
                else {
                    continue;
                };
                let mut moved = false;
                for _ in 0..count {
                    if !transfer(&mut **source, &mut **destination, from == to.up()) {
                        break;
                    }
                    moved = true;
                }
                if !moved {
                    continue;
                }
                let updates = [
                    (a, src.all_player_ids(), left.clone()),
                    (b, dst.all_player_ids(), right.clone()),
                ];
                drop(source);
                drop(destination);
                drop(all);
                for (key, ids, menu) in updates {
                    for id in ids {
                        if let Some(p) = self.get_player_by_id(id).await
                            && p.open_container.load() == Some(key)
                        {
                            p.set_container_content(Some(&mut *menu.lock().await)).await;
                        }
                    }
                }
                self.update_comparators(&from).await;
                self.update_comparators(&to).await;
            }
        }
    }
}
