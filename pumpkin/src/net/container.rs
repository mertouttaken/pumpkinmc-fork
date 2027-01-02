use crate::entity::player::Player;
use crate::server::Server;
use pumpkin_data::item::Item;
use pumpkin_data::screen::WindowType;
use pumpkin_inventory::Container;
use pumpkin_inventory::container_click::{
    Click, ClickType, DropType, KeyClick, MouseClick, MouseDragState, MouseDragType,
};
use pumpkin_inventory::drag_handler::DragHandler;
use pumpkin_inventory::player::{SLOT_BOOT, SLOT_CHEST, SLOT_HELM, SLOT_HOTBAR_START, SLOT_LEG};
use pumpkin_inventory::window_property::{WindowProperty, WindowPropertyTrait};
use pumpkin_inventory::{InventoryError, OptionallyCombinedContainer, container_click};
use pumpkin_protocol::client::play::{
    CCloseContainer, COpenScreen, CSetContainerContent, CSetContainerProperty, CSetContainerSlot,
};
use pumpkin_protocol::codec::slot::Slot;
use pumpkin_protocol::codec::var_int::VarInt;
use pumpkin_protocol::server::play::SClickContainer;
use pumpkin_util::text::TextComponent;
use pumpkin_util::{GameMode, MutableSplitSlice};
use pumpkin_world::item::ItemStack;
use std::sync::Arc;

fn validated_item_change<'a>(
    container: &mut OptionallyCombinedContainer<'a, 'a>,
    carried_item: &mut Option<ItemStack>,
    slot: usize,
    mouse_click: MouseClick,
    taking_crafted: bool,
) -> Result<(), InventoryError> {
    if slot >= container.all_slots_ref().len() {
        return Err(InventoryError::InvalidSlot);
    }
    if taking_crafted {
        return container.handle_item_change(carried_item, slot, mouse_click, true);
    }
    let max_stack = if let Some(carried) = carried_item.as_ref() {
        if !container.slot_accepts(slot, carried) {
            return Ok(());
        }
        let limit = container.slot_max_stack(slot, carried);
        if limit == 0 {
            return Ok(());
        }
        limit
    } else {
        0
    };
    let all_slots = container.all_slots();
    let current_slot = &mut *all_slots[slot];
    match (current_slot.as_mut(), carried_item.as_mut()) {
        (Some(current), Some(carried)) => {
            if *current == *carried {
                let room = max_stack.saturating_sub(current.item_count);
                let requested = match mouse_click {
                    MouseClick::Left => carried.item_count,
                    MouseClick::Right => 1,
                };
                let moved = requested.min(room).min(carried.item_count);
                current.item_count += moved;
                carried.item_count -= moved;
                if carried.item_count == 0 {
                    *carried_item = None;
                }
            } else if mouse_click == MouseClick::Left && carried.item_count <= max_stack {
                std::mem::swap(carried_item, current_slot);
            }
        }
        (None, Some(carried)) => {
            let requested = match mouse_click {
                MouseClick::Left => carried.item_count,
                MouseClick::Right => 1,
            };
            let moved = requested.min(max_stack);
            if moved == carried.item_count {
                std::mem::swap(carried_item, current_slot);
            } else {
                let mut placed = carried.clone();
                placed.item_count = moved;
                *current_slot = Some(placed);
                carried.item_count -= moved;
                if carried.item_count == 0 {
                    *carried_item = None;
                }
            }
        }
        (Some(_), None) => {
            pumpkin_inventory::handle_item_take(carried_item, current_slot, mouse_click);
        }
        (None, None) => (),
    }
    Ok(())
}

impl Player {
    pub async fn open_container(&self, server: &Server, window_type: WindowType) {
        server.drag_handler.cancel(self.entity_id()).await;
        self.bundle_selection
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let block = if let Some(id) = self.open_container.load() {
            self.world()
                .await
                .open_containers
                .read()
                .await
                .get(&id)
                .and_then(|view| view.get_block())
        } else {
            None
        };
        let view = self.get_open_container(server).await;
        let mut container = match view.as_ref() {
            Some(v) => Some(v.lock().await),
            None => return,
        };
        let mut inventory = self.inventory().lock().await;
        inventory.total_opened_containers = inventory.total_opened_containers % 100 + 1;
        let window_title = container
            .as_ref()
            .map_or_else(|| inventory.window_name(), |menu| menu.window_name());
        let title = match block.as_ref().map(|b| b.name) {
            Some(n) if n.ends_with("shulker_box") => {
                TextComponent::translate("container.shulkerBox", [])
            }
            Some("hopper") => TextComponent::translate("container.hopper", []),
            Some("chest" | "trapped_chest") => TextComponent::translate(
                if matches!(window_type, WindowType::Generic9x6) {
                    "container.chestDouble"
                } else {
                    "container.chest"
                },
                [],
            ),
            Some("smithing_table") => TextComponent::translate("container.upgrade", []),
            Some("cartography_table") => {
                TextComponent::translate("container.cartography_table", [])
            }
            Some("stonecutter") => TextComponent::translate("container.stonecutter", []),
            Some("loom") => TextComponent::translate("container.loom", []),
            Some("lectern") => TextComponent::translate("container.lectern", []),
            Some("smoker") => TextComponent::translate("container.smoker", []),
            Some("blast_furnace") => TextComponent::translate("container.blast_furnace", []),
            Some("dispenser") => TextComponent::translate("container.dispenser", []),
            Some("dropper") => TextComponent::translate("container.dropper", []),
            Some("enchanting_table") => TextComponent::translate("container.enchant", []),
            Some("beacon") => TextComponent::translate("container.beacon", []),
            Some("brewing_stand") => TextComponent::translate("container.brewing", []),
            Some("barrel") => TextComponent::translate("container.barrel", []),
            Some("ender_chest") => TextComponent::translate("container.enderchest", []),
            _ => TextComponent::text(window_title),
        };

        self.client
            .enqueue_packet(&COpenScreen::new(
                inventory.total_opened_containers.into(),
                VarInt(window_type as i32),
                &title,
            ))
            .await;
        drop(inventory);
        self.set_container_content(container.as_deref_mut()).await;
        if let Some(state) = container.as_ref().and_then(|menu| menu.furnace_state()) {
            for (key, value) in state.properties().into_iter().enumerate() {
                self.property(key as i16, value as i16).await;
            }
        }
        drop(container);
        if window_type == WindowType::Beacon {
            self.show_beacon(server).await;
        }
        if matches!(window_type, WindowType::Enchantment) {
            self.enchant_menu(server, None).await;
        }
    }

    pub async fn set_container_content(&self, container: Option<&mut Box<dyn Container>>) {
        self.set_container_content_for(container, None).await;
    }

    async fn set_container_content_for(
        &self,
        mut container: Option<&mut Box<dyn Container>>,
        expected: Option<u64>,
    ) {
        if expected.is_some_and(|id| self.open_container.load() != Some(id)) {
            return;
        }
        if let Some(menu) = container.as_deref_mut()
            && *menu.window_type() == WindowType::Crafter3x3
        {
            self.refresh_special(menu).await;
        }
        let mut inventory = self.inventory().lock().await;
        if expected.is_some_and(|id| self.open_container.load() != Some(id)) {
            return;
        }

        let total_opened_containers = inventory.total_opened_containers;
        let id = if container.is_some() {
            total_opened_containers
        } else {
            0
        };

        let lectern = container
            .as_ref()
            .is_some_and(|m| *m.window_type() == WindowType::Lectern);
        let container = OptionallyCombinedContainer::new(&mut inventory, container);

        let slots: Vec<Slot> = container
            .all_slots_ref()
            .into_iter()
            .take(if lectern { 1 } else { usize::MAX })
            .map(Slot::from)
            .collect();

        let carried_item = self.carried_item.lock().await;
        let carried_item = carried_item
            .as_ref()
            .map_or_else(Slot::empty, std::convert::Into::into);

        inventory.increment_state_id();
        let packet = CSetContainerContent::new(
            id.into(),
            (inventory.state_id).into(),
            &slots,
            &carried_item,
        );
        self.client.enqueue_packet(&packet).await;
    }

    pub async fn close_container(&self) {
        let id = self.inventory.lock().await.total_opened_containers;
        self.client
            .enqueue_packet(&CCloseContainer::new(id.into()))
            .await;
    }

    pub async fn set_container_property<T: WindowPropertyTrait>(
        &mut self,
        window_property: WindowProperty<T>,
    ) {
        let (id, value) = window_property.into_tuple();
        self.client
            .enqueue_packet(&CSetContainerProperty::new(
                self.inventory().lock().await.total_opened_containers.into(),
                id,
                value,
            ))
            .await;
    }

    pub async fn handle_click_container(
        &self,
        server: &Arc<Server>,
        packet: SClickContainer,
    ) -> Result<(), InventoryError> {
        if self.living_entity.health.load() <= 0.0 {
            return Ok(());
        }
        // A block can be removed while waiting for its menu. Revalidate the
        // exact storage before changing slots. Never wait for a registry writer
        // with the menu locked, since removal locks them in the other order.
        let (block_name, position, second, mut opened_container) =
            if let Some(id) = self.open_container.load() {
                loop {
                    let Some(storage) = self
                        .world()
                        .await
                        .try_get_container(self.entity_id(), id)
                        .await
                    else {
                        return Ok(());
                    };
                    let menu = storage.clone().lock_owned().await;
                    let menu_world = self.world().await;
                    let Ok(views) = menu_world.open_containers.try_read() else {
                        drop(menu);
                        continue;
                    };
                    let Some(view) = views.get(&id) else {
                        return Ok(());
                    };
                    if self.open_container.load() != Some(id)
                        || !view
                            .try_open(self.entity_id())
                            .is_some_and(|active| Arc::ptr_eq(&storage, active))
                    {
                        return Ok(());
                    }
                    break (
                        view.get_block().map(|b| b.name),
                        view.get_location(),
                        view.second,
                        Some(menu),
                    );
                }
            } else {
                (None, None, None, None)
            };
        let furnace_kind = block_name.and_then(crate::block::blocks::furnace::recipe_kind);
        let shulker = block_name.is_some_and(|name| name.ends_with("shulker_box"));
        let drag_handler = &server.drag_handler;

        let state_id = self.inventory().lock().await.state_id;
        // This is just checking for regular desync, client hasn't done anything malicious
        if state_id != packet.state_id.0 as u32 {
            drag_handler.cancel(self.entity_id()).await;
            self.bundle_selection
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take();
            self.set_container_content(opened_container.as_deref_mut())
                .await;
            return Ok(());
        }

        if opened_container.is_some() {
            let total_containers = self.inventory().lock().await.total_opened_containers;
            if packet.window_id.0 != total_containers {
                return Err(InventoryError::ClosedContainerInteract(self.entity_id()));
            }
        } else if packet.window_id.0 != 0 {
            return Err(InventoryError::ClosedContainerInteract(self.entity_id()));
        }

        let limit = opened_container
            .as_ref()
            .map_or(46, |m| m.all_slots_ref().len() + 36);
        if packet.slot >= 0 && packet.slot as usize >= limit {
            self.set_container_content(opened_container.as_deref_mut())
                .await;
            return Ok(());
        }
        if packet.slot < 0 && packet.slot != -999 {
            self.set_container_content(opened_container.as_deref_mut())
                .await;
            return Ok(());
        }
        let click = Click::new(packet.mode, packet.button, packet.slot)?;
        if !matches!(click.click_type, ClickType::MouseDrag { .. }) {
            drag_handler.cancel(self.entity_id()).await;
        }
        if opened_container.is_none()
            && self.gamemode.load() != pumpkin_util::GameMode::Creative
            && (SLOT_HELM..=SLOT_BOOT).contains(&(packet.slot as usize))
            && self.inventory.lock().await.armor_slots()[packet.slot as usize - SLOT_HELM]
                .is_some_and(|s| crate::entity::enchanting::level(s, "binding_curse") > 0)
        {
            self.set_container_content(None).await;
            self.sync_cursor().await;
            return Ok(());
        }
        if let Some(menu) = opened_container.as_deref_mut()
            && let Some(mut state) = menu.furnace_state()
        {
            let Some(kind) = furnace_kind else {
                return Ok(());
            };
            let before = menu.all_slots_ref()[2].map_or(0, |s| s.item_count);
            if self.furnace_click(menu, kind, &click).await {
                let after = menu.all_slots_ref()[2].map_or(0, |s| s.item_count);
                let xp = if after < before {
                    let xp = crate::block::blocks::furnace::earned_xp(kind, &state);
                    state.recipes = Default::default();
                    menu.set_furnace_state(state);
                    xp
                } else {
                    0
                };
                self.set_container_content(Some(menu)).await;
                self.sync_cursor().await;
                drop(opened_container);
                if xp > 0 {
                    crate::entity::experience_orb::ExperienceOrbEntity::spawn(
                        &self.world().await,
                        self.living_entity.entity.pos.load(),
                        xp,
                    )
                    .await;
                }
                self.send_whole_container_change(server).await?;
                if let Some(pos) = position {
                    self.world().await.update_comparators(&pos).await;
                }
                return Ok(());
            }
        }
        if let Some(menu) = opened_container.as_deref_mut()
            && *menu.window_type() == WindowType::Lectern
        {
            self.set_container_content(Some(menu)).await;
            return Ok(());
        }
        let mut used = false;
        if let Some(menu) = opened_container.as_deref_mut()
            && self.special_click(menu, &click, &mut used).await
        {
            self.set_container_content(Some(menu)).await;
            self.sync_cursor().await;
            drop(opened_container);
            if used
                && let Some(pos) = position
                && rand::random::<f64>()
                    < pumpkin_config::advanced_config()
                        .gameplay
                        .anvil_break_chance
            {
                use crate::block::fixtures::{prop, state};
                use pumpkin_data::block::Block;
                let world = self.world().await;
                if let Ok((b, old)) = world.get_block_and_block_state(&pos).await {
                    let next = match b.name {
                        "anvil" => Block::CHIPPED_ANVIL,
                        "chipped_anvil" => Block::DAMAGED_ANVIL,
                        "damaged_anvil" => Block::AIR,
                        _ => return Ok(()),
                    };
                    let id = if next.id == Block::AIR.id {
                        next.default_state_id
                    } else {
                        state(
                            &next,
                            next.default_state_id,
                            &[("facing", &prop(&b, old.id, "facing"))],
                        )
                    };
                    if world
                        .replace_block_state(&pos, old.id, id, crate::world::BlockFlags::NOTIFY_ALL)
                        .await
                        && next.id == Block::AIR.id
                    {
                        crate::block::blocks::close_workstations(&b, self, pos, server).await;
                    }
                }
            }
            return Ok(());
        }
        if let Some(menu) = opened_container.as_deref_mut() {
            let size = menu.all_slots_ref().len();
            if shulker
                && (!matches!(click.click_type, ClickType::MouseClick(_))
                    || (packet.slot >= 0
                        && (packet.slot as usize) < size
                        && self
                            .carried_item
                            .lock()
                            .await
                            .as_ref()
                            .is_some_and(|s| s.item.registry_key.ends_with("shulker_box"))))
            {
                self.set_container_content(Some(menu)).await;
                return Ok(());
            }

            if let Some(armor) = menu.horse_armor() {
                let is_llama = menu.is_llama_menu();
                let valid =
                    matches!(click.click_type, ClickType::MouseClick(_))
                        && self.carried_item.lock().await.as_ref().is_none_or(|s| {
                            match packet.slot {
                                0 => !is_llama && s.item.id == Item::SADDLE.id && s.item_count == 1,
                                1 => {
                                    if is_llama {
                                        s.item.registry_key.ends_with("_carpet")
                                            && s.item_count == 1
                                    } else {
                                        armor
                                            && s.item.registry_key.ends_with("_horse_armor")
                                            && s.item_count == 1
                                    }
                                }
                                _ => true,
                            }
                        });
                if !valid {
                    self.set_container_content(Some(menu)).await;
                    return Ok(());
                }
            }
            if packet.slot >= 0 && packet.slot as usize >= size + 36 {
                return Err(InventoryError::InvalidSlot);
            }
            if matches!(
                menu.window_type(),
                WindowType::Smithing | WindowType::CartographyTable
            ) {
                if packet.slot as usize == size - 1 {
                    let mut trim = None;
                    if matches!(click.click_type, ClickType::MouseClick(_)) {
                        let mut cursor = self.carried_item.lock().await;
                        if cursor.is_none() {
                            let mut slots = menu.all_slots();
                            if let Some(mut out) = crate::net::workstations::output(&slots) {
                                if size == 3
                                    && !self
                                        .world()
                                        .await
                                        .finish_map(
                                            &mut out,
                                            slots[1].as_ref().unwrap().item.registry_key,
                                        )
                                        .await
                                {
                                    drop(slots);
                                    drop(cursor);
                                    self.set_container_content(Some(menu)).await;
                                    return Ok(());
                                }

                                if size == 4
                                    && let Some(template) = slots[0].as_ref()
                                    && template
                                        .item
                                        .registry_key
                                        .ends_with("_armor_trim_smithing_template")
                                {
                                    trim = Some(format!(
                                        "{}_smithing_trim",
                                        template.item.registry_key
                                    ));
                                }
                                *cursor = Some(out);
                                for stack in slots[..size - 1].iter_mut() {
                                    if let Some(s) = stack.as_mut() {
                                        s.item_count -= 1;
                                        if s.item_count == 0 {
                                            **stack = None;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if let Some(recipe) = trim {
                        self.advancement_event("recipe_crafted", &recipe).await;
                    }
                    crate::net::workstations::refresh(&mut **menu);
                    self.set_container_content(Some(menu)).await;
                    return Ok(());
                }
                if !matches!(click.click_type, ClickType::MouseClick(_)) {
                    self.set_container_content(Some(menu)).await;
                    return Ok(());
                }
            }
        }
        let crafted_item_slot = opened_container
            .as_ref()
            .map_or(Some(0), |m| m.crafting_output_slot());
        if let Some(result) = crafted_item_slot
            && matches!(click.slot,container_click::Slot::Normal(i) if i==result)
        {
            let mut remainders = Vec::new();
            let mut crafted = None;
            let mut batches = 0;
            if matches!(
                click.click_type,
                ClickType::MouseClick(_) | ClickType::ShiftClick
            ) {
                let shift = matches!(click.click_type, ClickType::ShiftClick);
                let mut inv = self.inventory.lock().await;
                let mut combined =
                    OptionallyCombinedContainer::new(&mut inv, opened_container.as_deref_mut());
                combined.craft();
                if let Some(stack) = combined.crafted_item_slot().cloned() {
                    crafted = Some((i32::from(stack.item.id), i32::from(stack.item_count)));
                    let map_extend = pumpkin_inventory::crafting::is_map_extending(&stack);
                    if shift {
                        // Each batch must fit in full before consuming its ingredients.
                        let mut items = inv
                            .item_slots()
                            .iter()
                            .map(|s| s.cloned())
                            .collect::<Vec<_>>();
                        for _ in 0..64 {
                            let mut out = stack.clone();
                            if map_extend {
                                // A newly extended map receives a fresh map_id, so it needs an empty slot.
                                if !items.iter().any(Option::is_none)
                                    || !self.world().await.finish_map(&mut out, "paper").await
                                {
                                    break;
                                }
                            }
                            let mut next = items.clone();
                            if !super::recipes::insert(&mut next, out) {
                                break;
                            }
                            let mut combined = OptionallyCombinedContainer::new(
                                &mut inv,
                                opened_container.as_deref_mut(),
                            );
                            batches += 1;
                            combined.recipe_used(&mut remainders);
                            combined.craft();
                            items = next;
                            if !combined
                                .crafted_item_slot()
                                .is_some_and(|s| s == &stack && s.item_count == stack.item_count)
                            {
                                break;
                            }
                        }
                        for (slot, item) in inv.iter_items_mut().zip(items) {
                            *slot = item;
                        }
                    } else {
                        let mut cursor = self.carried_item.lock().await;
                        let taken = if map_extend {
                            if cursor.is_none() {
                                let mut out = stack;
                                if self.world().await.finish_map(&mut out, "paper").await {
                                    *cursor = Some(out);
                                    true
                                } else {
                                    false
                                }
                            } else {
                                false
                            }
                        } else {
                            match cursor.as_mut() {
                                None => {
                                    *cursor = Some(stack);
                                    true
                                }
                                Some(s)
                                    if *s == stack
                                        && s.item_count.saturating_add(stack.item_count)
                                            <= s.item.components.max_stack_size =>
                                {
                                    s.item_count += stack.item_count;
                                    true
                                }
                                _ => false,
                            }
                        };
                        if taken {
                            batches += 1;
                            combined.recipe_used(&mut remainders);
                            combined.craft();
                        }
                    }
                }
            }
            // The shift-click snapshot is committed and the inventory lock released.
            if let Some((id, count)) = crafted
                && batches > 0
            {
                self.increment_stat(super::progression::STAT_CRAFTED, id, count * batches)
                    .await;
            }
            for stack in remainders {
                self.return_stack(stack).await;
            }
            self.set_container_content(opened_container.as_deref_mut())
                .await;
            return Ok(());
        }
        let mut update_whole_container = matches!(click.click_type, ClickType::ShiftClick);

        let click_slot = click.slot;
        let brewing_take = opened_container.as_ref().and_then(|menu| {
            if *menu.window_type() != WindowType::BrewingStand
                || !(0..3).contains(&packet.slot)
                || !matches!(
                    click.click_type,
                    ClickType::ShiftClick | ClickType::MouseClick(_)
                )
            {
                return None;
            }
            let item = menu.all_slots_ref()[packet.slot as usize]?;
            matches!(
                item.item.registry_key,
                "potion" | "splash_potion" | "lingering_potion"
            )
            .then_some(item.clone())
        });
        let skip_sync = matches!(
            click.click_type,
            ClickType::MouseDrag {
                drag_state: MouseDragState::Start(_) | MouseDragState::AddSlot(_)
            }
        );
        self.match_click_behaviour(
            opened_container.as_deref_mut(),
            click,
            drag_handler,
            &mut update_whole_container,
            false,
        )
        .await?;
        if let Some(before) = brewing_take
            && let Some(menu) = opened_container.as_ref()
            && menu.all_slots_ref()[packet.slot as usize].is_none_or(|after| after != &before)
        {
            self.advancement_event("brewed_potion", "").await;
        }
        if let Some(menu) = opened_container.as_deref_mut()
            && matches!(
                menu.window_type(),
                WindowType::Smithing | WindowType::CartographyTable
            )
        {
            crate::net::workstations::refresh(&mut **menu);
            self.set_container_content(Some(menu)).await;
            return Ok(());
        }
        if !skip_sync && crafted_item_slot.is_some() {
            let mut inventory = self.inventory.lock().await;
            OptionallyCombinedContainer::new(&mut inventory, opened_container.as_deref_mut())
                .craft();
        }
        if let Some(menu) = opened_container.as_deref_mut() {
            self.refresh_special(menu).await;
        }
        if !skip_sync {
            self.set_container_content(opened_container.as_deref_mut())
                .await;
            self.sync_cursor().await;
        }
        let shared_change = !skip_sync
            && opened_container.as_ref().is_some_and(|menu| {
                update_whole_container
                    || matches!(click_slot, container_click::Slot::Normal(index)
                if index < menu.all_slots_ref().len())
            });
        // Redstone may enter the same inventory again. Release the menu first.
        drop(opened_container);
        if shared_change {
            self.send_whole_container_change(server).await?;
            if let Some(name) = block_name
                && crate::block::storage::container_slot_limit(name).is_some()
            {
                let world = self.world().await;
                for pos in position.into_iter().chain(second) {
                    world.update_comparators(&pos).await;
                }
            }
        }
        Ok(())
    }

    pub async fn handle_decrease_item(
        &self,
        _server: &Server,
        slot_index: i16,
        item_stack: Option<&ItemStack>,
        state_id: &mut u32,
    ) -> Result<(), InventoryError> {
        // TODO: this will not update hotbar when server admin is peeking
        // TODO: check and iterate over all players in player inventory
        let slot = Slot::from(item_stack);
        *state_id += 1;
        let packet = CSetContainerSlot::new(0, *state_id as i32, slot_index, &slot);
        self.client.enqueue_packet(&packet).await;
        Ok(())
    }

    async fn match_click_behaviour(
        &self,
        opened_container: Option<&mut Box<dyn Container>>,
        click: Click,
        drag_handler: &DragHandler,
        update_whole_container: &mut bool,
        using_crafting_slot: bool,
    ) -> Result<(), InventoryError> {
        match click.click_type {
            ClickType::MouseClick(mouse_click) => {
                self.mouse_click(
                    opened_container,
                    mouse_click,
                    click.slot,
                    using_crafting_slot,
                )
                .await
            }
            ClickType::ShiftClick => {
                self.shift_mouse_click(opened_container, click.slot, using_crafting_slot)
                    .await
            }
            ClickType::KeyClick(key_click) => match click.slot {
                container_click::Slot::Normal(slot) => {
                    self.number_button_pressed(
                        opened_container,
                        key_click,
                        slot,
                        using_crafting_slot,
                    )
                    .await
                }
                container_click::Slot::OutsideInventory => Err(InventoryError::InvalidPacket),
            },
            ClickType::CreativePickItem => {
                if let container_click::Slot::Normal(slot) = click.slot {
                    self.creative_pick_item(opened_container, slot).await
                } else {
                    Err(InventoryError::InvalidPacket)
                }
            }
            ClickType::DoubleClick => {
                *update_whole_container = true;
                if let container_click::Slot::Normal(slot) = click.slot {
                    self.double_click(opened_container, slot).await
                } else {
                    Err(InventoryError::InvalidPacket)
                }
            }
            ClickType::MouseDrag { drag_state } => {
                if drag_state == MouseDragState::End {
                    *update_whole_container = true;
                }
                self.mouse_drag(drag_handler, opened_container, drag_state)
                    .await
            }
            ClickType::DropType(drop_type) => {
                if let container_click::Slot::Normal(slot) = click.slot {
                    let mut inventory = self.inventory().lock().await;
                    let mut container =
                        OptionallyCombinedContainer::new(&mut inventory, opened_container);
                    let slots = container.all_slots();

                    self.drop_from_slot(slots[slot], matches!(drop_type, DropType::FullStack))
                        .await;
                }
                Ok(())
            }
        }
    }

    async fn mouse_click(
        &self,
        opened_container: Option<&mut Box<dyn Container>>,
        mouse_click: MouseClick,
        slot: container_click::Slot,
        taking_crafted: bool,
    ) -> Result<(), InventoryError> {
        let mut inventory = self.inventory().lock().await;
        let mut container = OptionallyCombinedContainer::new(&mut inventory, opened_container);
        let mut carried_item = self.carried_item.lock().await;
        match slot {
            container_click::Slot::Normal(slot) => {
                if mouse_click == MouseClick::Right && !taking_crafted {
                    let target_limit = carried_item
                        .as_ref()
                        .and_then(crate::net::workstations::bundle_top)
                        .map(|top| {
                            if container.slot_accepts(slot, &top) {
                                container.slot_max_stack(slot, &top)
                            } else {
                                0
                            }
                        });
                    let mut slots = container.all_slots();
                    if let Some(target) = slots.get_mut(slot)
                        && self.bundle_click(slot, &mut carried_item, target, target_limit)
                    {
                        return Ok(());
                    }
                }
                validated_item_change(
                    &mut container,
                    &mut carried_item,
                    slot,
                    mouse_click,
                    taking_crafted,
                )
            }
            container_click::Slot::OutsideInventory => {
                self.drop_from_slot(&mut carried_item, mouse_click == MouseClick::Left)
                    .await;
                Ok(())
            }
        }
    }

    /// TODO: Allow equiping/de equiping armor and allow taking items from crafting grid
    async fn shift_mouse_click(
        &self,
        opened_container: Option<&mut Box<dyn Container>>,
        slot: container_click::Slot,
        _taking_crafted: bool,
    ) -> Result<(), InventoryError> {
        let mut inventory = self.inventory().lock().await;
        let has_container = opened_container.is_some();
        let output = opened_container
            .as_ref()
            .and_then(|m| m.crafting_output_slot());
        let container_size = opened_container
            .as_ref()
            .map_or(0, |c| c.all_slots_ref().len());
        let mut container = OptionallyCombinedContainer::new(&mut inventory, opened_container);

        match slot {
            container_click::Slot::Normal(slot) => {
                let total_slots = container.all_slots_ref().len();
                if slot >= total_slots {
                    return Err(InventoryError::InvalidSlot);
                }
                let Some(clicked_snapshot) = container.all_slots_ref()[slot].cloned() else {
                    return Ok(());
                };

                // Define the two inventories and determine which one contains the source slot
                let (inv1_range, inv2_range) = if has_container {
                    // When container is open:
                    // Inv1 = Container slots (0 to container_size-1)
                    // Inv2 = Player inventory (container_size to end)
                    ((0..container_size), (container_size..total_slots))
                } else {
                    // When no container:
                    // Inv1 = Hotbar (36-45)
                    // Inv2 = Main inventory (9-36)
                    ((36..45), (9..36))
                };

                // Determine which inventory we're moving from and to
                let (source_inv, target_inv) = if inv1_range.contains(&slot) {
                    (&inv1_range, &inv2_range)
                } else if inv2_range.contains(&slot) {
                    (&inv2_range, &inv1_range)
                } else {
                    // When moving from top slots to inventory
                    (&(0..9), &(9..45))
                };

                // If moving to hotbar, reverse the order to fill from right to left
                let mut target_slots: Vec<usize> =
                    if has_container && source_inv.contains(&slot) && source_inv == &inv1_range {
                        target_inv.clone().rev().collect()
                    } else {
                        target_inv.clone().collect()
                    };

                target_slots.retain(|i| Some(*i) != output);
                if has_container && source_inv == &inv2_range {
                    if *container.window_type() == WindowType::Enchantment
                        && clicked_snapshot.item.registry_key == "lapis_lazuli"
                    {
                        target_slots.retain(|&i| i == 1);
                    } else if *container.window_type() == WindowType::BrewingStand
                        && clicked_snapshot.item.registry_key == "blaze_powder"
                        && let Some(pos) = target_slots.iter().position(|&i| i == 4)
                    {
                        let fuel = target_slots.remove(pos);
                        target_slots.insert(0, fuel);
                    }
                }
                let target_limits: Vec<(usize, u8)> = target_slots
                    .into_iter()
                    .filter(|&i| container.slot_accepts(i, &clicked_snapshot))
                    .filter_map(|i| {
                        let max = container.slot_max_stack(i, &clicked_snapshot);
                        (max > 0).then_some((i, max))
                    })
                    .collect();

                let mut all_slots = container.all_slots();
                let (item_stack, mut split_slice) =
                    MutableSplitSlice::extract_ith(&mut all_slots, slot);
                let Some(clicked_item_stack) = item_stack else {
                    return Ok(());
                };

                // Handle armor slots (max 1 item per armor slot, e.g. stacked carved_pumpkin/skulls)
                if !has_container {
                    let armor_slot = if slot != SLOT_HELM
                        && clicked_item_stack.is_helmet()
                        && split_slice[SLOT_HELM].is_none()
                    {
                        Some(SLOT_HELM)
                    } else if slot != SLOT_CHEST
                        && clicked_item_stack.is_chestplate()
                        && split_slice[SLOT_CHEST].is_none()
                    {
                        Some(SLOT_CHEST)
                    } else if slot != SLOT_LEG
                        && clicked_item_stack.is_leggings()
                        && split_slice[SLOT_LEG].is_none()
                    {
                        Some(SLOT_LEG)
                    } else if slot != SLOT_BOOT
                        && clicked_item_stack.is_boots()
                        && split_slice[SLOT_BOOT].is_none()
                    {
                        Some(SLOT_BOOT)
                    } else {
                        None
                    };
                    if let Some(target) = armor_slot {
                        let mut single = clicked_item_stack.clone();
                        single.item_count = 1;
                        *split_slice[target] = Some(single);
                        clicked_item_stack.item_count -= 1;
                        if clicked_item_stack.item_count == 0 {
                            **item_stack = None;
                        }
                        return Ok(());
                    }
                }

                // First try to stack with existing items
                for &(target_idx, max_stack_size) in &target_limits {
                    if let Some(target_item) = split_slice[target_idx].as_mut() {
                        if *target_item == *clicked_item_stack
                            && target_item.item_count < max_stack_size
                        {
                            let space_in_stack = max_stack_size - target_item.item_count;
                            let amount_to_add = clicked_item_stack.item_count.min(space_in_stack);
                            target_item.item_count += amount_to_add;
                            clicked_item_stack.item_count -= amount_to_add;

                            if clicked_item_stack.item_count == 0 {
                                **item_stack = None;
                                return Ok(());
                            }
                        }
                    }
                }

                // Then try to place in empty slots
                for (target_idx, max_stack_size) in target_limits {
                    if split_slice[target_idx].is_none()
                        || split_slice[target_idx]
                            .as_ref()
                            .is_some_and(|item| item.item_count == 0)
                    {
                        if clicked_item_stack.item_count <= max_stack_size {
                            std::mem::swap(split_slice[target_idx], *item_stack);
                            return Ok(());
                        }
                        let mut moved = clicked_item_stack.clone();
                        moved.item_count = max_stack_size;
                        *split_slice[target_idx] = Some(moved);
                        clicked_item_stack.item_count -= max_stack_size;
                        if clicked_item_stack.item_count == 0 {
                            **item_stack = None;
                            return Ok(());
                        }
                    }
                }
            }
            container_click::Slot::OutsideInventory => (),
        };
        Ok(())
    }

    async fn number_button_pressed(
        &self,
        opened_container: Option<&mut Box<dyn Container>>,
        key_click: KeyClick,
        slot: usize,
        taking_crafted: bool,
    ) -> Result<(), InventoryError> {
        let changing_slot = match key_click {
            KeyClick::Slot(slot) => slot as usize + SLOT_HOTBAR_START,
            KeyClick::Offhand => 45,
        };
        let mut inventory = self.inventory().lock().await;
        if opened_container.as_ref().map_or(slot, |m| {
            slot.checked_sub(m.all_slots_ref().len())
                .map_or(usize::MAX, |i| 9 + i)
        }) == changing_slot
        {
            return Ok(());
        }
        let mut changing_item_slot = inventory.get_slot(changing_slot)?.clone();
        let mut container = OptionallyCombinedContainer::new(&mut inventory, opened_container);

        validated_item_change(
            &mut container,
            &mut changing_item_slot,
            slot,
            MouseClick::Left,
            taking_crafted,
        )?;
        *inventory.get_slot(changing_slot)? = changing_item_slot;
        Ok(())
    }

    async fn creative_pick_item(
        &self,
        opened_container: Option<&mut Box<dyn Container>>,
        slot: usize,
    ) -> Result<(), InventoryError> {
        if self.gamemode.load() != GameMode::Creative {
            return Err(InventoryError::PermissionError);
        }
        let mut inventory = self.inventory().lock().await;
        let mut container = OptionallyCombinedContainer::new(&mut inventory, opened_container);
        if let Some(Some(item)) = container.all_slots().get_mut(slot) {
            let mut carried_item = self.carried_item.lock().await;
            *carried_item = Some(item.clone());
        }
        Ok(())
    }

    async fn double_click(
        &self,
        opened_container: Option<&mut Box<dyn Container>>,
        _slot: usize,
    ) -> Result<(), InventoryError> {
        let container_is_player =
            opened_container.is_none() && self.gamemode.load() != pumpkin_util::GameMode::Creative;
        let mut inventory = self.inventory().lock().await;
        let mut container = OptionallyCombinedContainer::new(&mut inventory, opened_container);
        let mut carried_item = self.carried_item.lock().await;
        let Some(carried_item) = carried_item.as_mut() else {
            return Ok(());
        };

        // Iterate directly over container slots to modify them in place'

        let output = match container.window_type() {
            WindowType::Stonecutter => Some(1),
            WindowType::Loom => Some(3),
            WindowType::Lectern => Some(0),
            WindowType::Merchant
            | WindowType::Grindstone
            | WindowType::Anvil
            | WindowType::Furnace => Some(2),
            WindowType::Crafter3x3 => Some(9),
            _ => container.crafting_output_slot(),
        };
        for (index, slot) in container.all_slots().into_vec().into_iter().enumerate() {
            if Some(index) == output
                || (container_is_player
                    && (SLOT_HELM..=SLOT_BOOT).contains(&index)
                    && slot
                        .as_ref()
                        .is_some_and(|s| crate::entity::enchanting::level(s, "binding_curse") > 0))
            {
                continue;
            }
            if let Some(itemstack) = slot
                && *itemstack == *carried_item
            {
                let room = carried_item
                    .item
                    .components
                    .max_stack_size
                    .saturating_sub(carried_item.item_count);
                if room == 0 {
                    break;
                }
                let moved = room.min(itemstack.item_count);
                carried_item.item_count += moved;
                itemstack.item_count -= moved;
                if itemstack.item_count == 0 {
                    *slot = None;
                }
                if moved == room {
                    break;
                }
            }
        }
        Ok(())
    }

    async fn mouse_drag(
        &self,
        drag_handler: &DragHandler,
        opened_container: Option<&mut Box<dyn Container>>,
        mouse_drag_state: MouseDragState,
    ) -> Result<(), InventoryError> {
        let player_id = self.entity_id();
        let container_id = player_id as u64;
        match mouse_drag_state {
            MouseDragState::Start(drag_type) => {
                if drag_type == MouseDragType::Middle && self.gamemode.load() != GameMode::Creative
                {
                    Err(InventoryError::PermissionError)?;
                }
                drag_handler
                    .new_drag(container_id, player_id, drag_type)
                    .await
            }
            MouseDragState::AddSlot(slot) => {
                let output = opened_container
                    .as_ref()
                    .map_or(Some(0), |m| m.crafting_output_slot());
                if Some(slot) == output {
                    return Ok(());
                }
                drag_handler.add_slot(container_id, player_id, slot).await
            }
            MouseDragState::End => {
                let mut inventory = self.inventory().lock().await;
                let mut container =
                    OptionallyCombinedContainer::new(&mut inventory, opened_container);
                let mut carried_item = self.carried_item.lock().await;
                drag_handler
                    .apply_drag(
                        &mut carried_item,
                        &mut container,
                        &container_id,
                        player_id,
                        self.gamemode.load() == GameMode::Creative,
                    )
                    .await
            }
        }
    }

    pub async fn send_whole_container_change(
        &self,
        _server: &Server,
    ) -> Result<(), InventoryError> {
        let Some(id) = self.open_container.load() else {
            return Ok(());
        };
        let (storage, viewers) = {
            let menu_world = self.world().await;
            let views = menu_world.open_containers.read().await;
            let Some(view) = views.get(&id) else {
                return Ok(());
            };
            let Some(storage) = view.try_open(self.entity_id()) else {
                return Ok(());
            };
            let storage = storage.clone();
            let mut viewers = Vec::new();
            for (&cid, other) in views.iter() {
                if cid == id || Arc::ptr_eq(&other.contents(), &storage) {
                    for pid in other.all_player_ids() {
                        if pid != self.entity_id() {
                            viewers.push((cid, pid));
                        }
                    }
                }
            }
            (storage, viewers)
        };
        if viewers.is_empty() {
            return Ok(());
        }
        let world = self.world().await;
        for (cid, viewer) in viewers {
            let Some(player) = world.get_player_by_id(viewer).await else {
                continue;
            };
            player.sync_shared_menu(&world, cid, &storage).await;
        }
        Ok(())
    }

    pub(crate) async fn sync_shared_menu(
        &self,
        world: &crate::world::World,
        id: u64,
        storage: &Arc<tokio::sync::Mutex<Box<dyn Container>>>,
    ) {
        // Keep the source menu locked through the snapshot. Never wait on a
        // registry writer with that lock held: removal takes the locks in reverse.
        while self.open_container.load() == Some(id) {
            let mut menu = storage.lock().await;
            let Ok(views) = world.open_containers.try_read() else {
                drop(menu);
                drop(world.open_containers.read().await);
                continue;
            };
            if !views
                .get(&id)
                .and_then(|v| v.try_open(self.entity_id()))
                .is_some_and(|active| Arc::ptr_eq(active, storage))
            {
                return;
            }
            drop(views);
            self.set_container_content_for(Some(&mut menu), Some(id))
                .await;
            return;
        }
    }

    pub async fn get_open_container(
        &self,
        _server: &Server,
    ) -> Option<Arc<tokio::sync::Mutex<Box<dyn Container>>>> {
        match self.open_container.load() {
            Some(id) => {
                self.world()
                    .await
                    .try_get_container(self.entity_id(), id)
                    .await
            }
            None => None,
        }
    }

    // TODO: Use this method when actually picking up items instead of just the command
    async fn pickup_items(&self, item: Item, amount: u32) {
        let mut amount_left = amount;
        let max_stack = item.components.max_stack_size;
        let mut inventory = self.inventory().lock().await;

        while let Some(slot) = inventory.get_pickup_item_slot(item.id) {
            let item_stack = inventory
                .get_slot(slot)
                .expect("We just called a method that said this was a valid slot");

            if let Some(item_stack) = item_stack {
                let amount_to_add = max_stack - item_stack.item_count;
                if let Some(new_amount_left) = amount_left.checked_sub(u32::from(amount_to_add)) {
                    item_stack.item_count = max_stack;
                    amount_left = new_amount_left;
                } else {
                    // This is safe because amount left is less than amount_to_add which is a u8
                    item_stack.item_count = max_stack - (amount_to_add - amount_left as u8);
                    // Return here because if we have less than the max amount left then the whole
                    // stack will be moved
                    return;
                }
            } else if let Some(new_amount_left) = amount_left.checked_sub(u32::from(max_stack)) {
                *item_stack = Some(ItemStack {
                    patch: Default::default(),
                    item: item.clone(),
                    item_count: max_stack,
                });
                amount_left = new_amount_left;
            } else {
                *item_stack = Some(ItemStack {
                    patch: Default::default(),
                    item: item.clone(),
                    // This is safe because amount left is less than max_stack which is a u8
                    item_count: amount_left as u8,
                });
                // Return here because if we have less than the max amount left then the whole
                // stack will be moved
                return;
            }
        }

        log::warn!(
            "{amount} items were discarded because dropping them to the ground is not implemented"
        );
    }

    /// Add items to inventory if there's space, else drop them to the ground.
    ///
    /// This method automatically syncs changes with the client.
    pub async fn give_items(&self, item: Item, amount: u32) {
        self.pickup_items(item, amount).await;
        self.set_container_content(None).await;
    }
}
