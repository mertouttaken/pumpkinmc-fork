use crate::{entity::player::Player, server::Server};
use pumpkin_data::{
    entity::EffectType as Effect, item::Item, packet::serverbound as ids, screen::WindowType as W,
};
use pumpkin_inventory::{
    Container, OpenContainer,
    container_click::{Click, ClickType, Slot as Target},
    player::PlayerInventory,
};
use pumpkin_protocol::{
    client::play::{CSetContainerProperty, inventory::*},
    codec::slot::Slot,
    codec::var_int::VarInt,
    ser::{NetworkReadExt, ReadingError},
};
use pumpkin_util::{GameMode, math::position::BlockPos};
use pumpkin_world::item::ItemStack;
use std::{
    collections::{HashMap, HashSet},
    sync::atomic::Ordering::Relaxed,
};
use tokio::sync::Mutex;

#[derive(Default)]
pub struct MenuState {
    local: Mutex<Local>,
    cooldowns: Mutex<HashMap<String, i32>>,
    pub(super) hidden: Mutex<HashSet<i32>>,
    pub(super) seen: Mutex<HashSet<i32>>,
}
#[derive(Default)]
struct Local {
    selection: super::cutting::Selection,
    name: Option<String>,
    trader: Option<i32>,
    trader_uuid: Option<uuid::Uuid>,
    trade: usize,
    offers: Vec<crate::entity::mob::trades::Trade>,
    uses: Vec<i32>,
    level: u8,
    xp: u32,
}
impl MenuState {
    pub async fn clear(&self) {
        *self.local.lock().await = Local::default();
    }
}

pub(super) fn var(out: &mut Vec<u8>, mut value: usize) {
    while value >= 128 {
        out.push(value as u8 | 128);
        value >>= 7;
    }
    out.push(value as u8);
}
pub(crate) fn string(out: &mut Vec<u8>, s: &str) {
    var(out, s.len());
    out.extend_from_slice(s.as_bytes());
}

// Java's anonymous NBT strings use modified UTF-8, including surrogate pairs.
pub(crate) fn plain_text(s: &str) -> Vec<u8> {
    let mut out = vec![8, 0, 0];
    for c in s.encode_utf16() {
        match c {
            1..=127 => out.push(c as u8),
            0..=2047 => out.extend([192 | (c >> 6) as u8, 128 | (c & 63) as u8]),
            _ => out.extend([
                224 | (c >> 12) as u8,
                128 | ((c >> 6) & 63) as u8,
                128 | (c & 63) as u8,
            ]),
        }
    }
    let len = (out.len() - 3) as u16;
    out[1..3].copy_from_slice(&len.to_be_bytes());
    out
}
fn bad() -> ReadingError {
    ReadingError::Message("Invalid menu packet".into())
}
fn flag(input: &mut &[u8]) -> Result<bool, ReadingError> {
    match input.get_u8_be()? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(bad()),
    }
}
fn text(input: &mut &[u8], max: usize, lines: bool) -> Result<String, ReadingError> {
    let value = input.get_string_bounded(max)?;
    if value
        .chars()
        .any(|c| c == '§' || (c.is_control() && !(lines && c == '\n')))
    {
        return Err(bad());
    }
    Ok(value)
}
fn end(input: &[u8]) -> Result<(), ReadingError> {
    if input.is_empty() { Ok(()) } else { Err(bad()) }
}
fn patch(stack: &mut ItemStack, id: i32, payload: Option<Vec<u8>>) {
    stack.patch.added.retain(|(key, _)| *key != id);
    stack.patch.removed.retain(|key| *key != id);
    if let Some(data) = payload {
        stack.patch.added.push((id, data));
    }
}

impl Player {
    pub(crate) async fn window_id(&self) -> i32 {
        if self.open_container.load().is_none() {
            0
        } else {
            self.inventory.lock().await.total_opened_containers
        }
    }
    pub(crate) async fn sync_cursor(&self) {
        let stack = Slot::from(self.carried_item.lock().await.as_ref());
        self.client.enqueue_packet(&CCursor(stack)).await;
    }
    pub(crate) async fn sync_inventory_slot(&self, inv: &mut PlayerInventory, index: usize) {
        let raw = match index {
            36..=44 => index - 36,
            9..=35 => index,
            45 => 40,
            5..=8 => 44 - index,
            _ => return,
        };
        if let Ok(s) = inv.get_slot(index) {
            self.client
                .enqueue_packet(&CInventorySlot {
                    index: VarInt(raw as i32),
                    stack: Slot::from(s.as_ref()),
                })
                .await;
        }
    }
    pub(crate) async fn menu_in_reach(&self, _server: &Server) -> bool {
        let Some(key) = self.open_container.load() else {
            return true;
        };
        let (pos, block, entity_uuid) = {
            let menu_world = self.world().await;
            let views = menu_world.open_containers.read().await;
            let Some(view) = views.get(&key) else {
                return false;
            };
            if view.try_open(self.entity_id()).is_none() {
                return false;
            }
            (
                view.get_location(),
                view.get_block(),
                view.get_entity_uuid(),
            )
        };
        if let (Some(pos), Some(block)) = (pos, block) {
            return self.can_interact_with_block_at(&pos, 1.)
                && self.world().await.get_block(&pos).await.is_ok_and(|b| {
                    b.id == block.id || (b.name.ends_with("anvil") && block.name.ends_with("anvil"))
                });
        }
        if let Some(bytes) = entity_uuid {
            let uuid = uuid::Uuid::from_bytes(bytes);
            let target = self.world().await.entities.read().await.get(&uuid).cloned();
            return target.is_some_and(|target| {
                target
                    .get_living_entity()
                    .is_none_or(|living| living.health.load() > 0.0)
                    && target
                        .get_entity()
                        .bounding_box
                        .load()
                        .squared_magnitude(self.living_entity.entity.pos.load())
                        <= 25.
            });
        }
        let trader = self.menus.local.lock().await.trader;
        if let Some(id) = trader {
            return self
                .world()
                .await
                .get_entity_by_id(id)
                .await
                .is_some_and(|target| {
                    target
                        .get_entity()
                        .bounding_box
                        .load()
                        .squared_magnitude(self.living_entity.entity.pos.load())
                        <= 25.
                });
        }
        true
    }
    pub(crate) async fn resync_menu(&self, server: &Server) {
        server.drag_handler.cancel(self.entity_id()).await;
        self.bundle_selection
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(menu) = self.get_open_container(server).await {
            let mut menu = menu.lock().await;
            self.set_container_content(Some(&mut menu)).await;
        } else {
            self.send_inventory().await;
        }
        self.sync_cursor().await;
    }
    pub(crate) async fn on_item_cooldown(&self, key: &str) -> bool {
        let now = self.tick_counter.load(Relaxed);
        self.menus
            .cooldowns
            .lock()
            .await
            .get(key)
            .is_some_and(|end| end.wrapping_sub(now) > 0)
    }
    pub(crate) async fn begin_stack_cooldown(
        &self,
        stack: &pumpkin_world::item::ItemStack,
        default: i32,
    ) -> bool {
        match crate::entity::components::cooldown(stack, default) {
            Some((key, ticks)) => self.begin_cooldown(key, ticks).await,
            None => true,
        }
    }
    pub(crate) async fn begin_cooldown(&self, key: &str, ticks: i32) -> bool {
        let now = self.tick_counter.load(Relaxed);
        let mut times = self.menus.cooldowns.lock().await;
        if times.get(key).is_some_and(|end| end.wrapping_sub(now) > 0) {
            return false;
        }
        times.retain(|_, end| end.wrapping_sub(now) > 0);
        if times.len() >= 256 {
            return false;
        }
        times.insert(key.to_owned(), now.wrapping_add(ticks));
        drop(times);
        self.client
            .enqueue_packet(&CCooldown {
                group: &if key.contains(':') {
                    key.to_owned()
                } else {
                    format!("minecraft:{key}")
                },
                ticks: VarInt(ticks),
            })
            .await;
        true
    }
    async fn edit_book(&self, mut input: &[u8]) -> Result<(), ReadingError> {
        let index = input.get_var_int()?.0;
        let n = input.get_var_int()?.0;
        if !(0..=100).contains(&n) {
            return Err(bad());
        }
        let mut pages = Vec::new();
        for _ in 0..n {
            pages.push(text(&mut input, 1024, true)?);
        }
        let title = if flag(&mut input)? {
            Some(text(&mut input, 32, false)?)
        } else {
            None
        };
        end(input)?;
        let slot = match index {
            0..=8 => index as usize + 36,
            40 => 45,
            _ => return Err(bad()),
        };
        let mut inv = self.inventory.lock().await;
        if slot != 45 && slot != inv.get_selected_slot() {
            return Ok(());
        }
        if let Ok(Some(s)) = inv.get_slot(slot)
            && s.item.id == Item::WRITABLE_BOOK.id
            && s.item_count == 1
        {
            let mut data = Vec::new();
            let signed = title.is_some();
            if let Some(title) = title {
                if title.trim().is_empty() {
                    return Ok(());
                }
                string(&mut data, title.trim());
                data.push(0);
                string(&mut data, &self.gameprofile.name);
                data.push(0);
                s.item = Item::WRITTEN_BOOK;
            }
            var(&mut data, pages.len());
            for page in pages {
                if signed {
                    data.extend(plain_text(&page));
                } else {
                    string(&mut data, &page);
                }
                data.push(0);
            }
            if signed {
                data.push(1);
            }
            patch(s, 43, None);
            patch(s, 44, None);
            patch(s, if signed { 44 } else { 43 }, Some(data));
        }
        self.sync_inventory_slot(&mut inv, slot).await;
        Ok(())
    }
    pub(crate) async fn menu_packet(
        &self,
        server: &Server,
        id: i32,
        mut input: &[u8],
    ) -> Result<(), ReadingError> {
        if self.gamemode.load() == GameMode::Spectator {
            self.resync_menu(server).await;
            return Ok(());
        }
        let window = self.window_id().await;
        if id == ids::PLAY_EDIT_BOOK && window == 0 {
            return self.edit_book(input).await;
        }
        if id == ids::PLAY_PLACE_RECIPE {
            let target = input.get_var_int()?.0;
            let recipe = input.get_var_int()?.0;
            let all = flag(&mut input)?;
            end(input)?;
            if target == window {
                self.place_recipe(server, recipe, all).await;
            } else {
                self.resync_menu(server).await;
            }
            return Ok(());
        }
        let Some(key) = self.open_container.load() else {
            return Ok(());
        };
        let pos = self
            .world()
            .await
            .open_containers
            .read()
            .await
            .get(&key)
            .and_then(|v| v.get_location());
        if pos.is_some_and(|p| !self.can_interact_with_block_at(&p, 1.)) {
            return Ok(());
        }
        let mut menu = loop {
            let Some(storage) = self
                .world()
                .await
                .try_get_container(self.entity_id(), key)
                .await
            else {
                return Ok(());
            };
            let locked = storage.clone().lock_owned().await;
            let menu_world = self.world().await;
            let Ok(views) = menu_world.open_containers.try_read() else {
                drop(locked);
                continue;
            };
            let Some(entry) = views.get(&key) else {
                return Ok(());
            };
            if self.open_container.load() != Some(key)
                || !entry
                    .try_open(self.entity_id())
                    .is_some_and(|active| std::sync::Arc::ptr_eq(&storage, active))
            {
                return Ok(());
            }
            break locked;
        };
        match (id, *menu.window_type()) {
            (ids::PLAY_CONTAINER_SLOT_STATE_CHANGED, W::Crafter3x3) => {
                let slot = input.get_var_int()?.0;
                let target = input.get_var_int()?.0;
                let enabled = flag(&mut input)?;
                end(input)?;
                if target == window
                    && (0..9).contains(&slot)
                    && menu.all_slots_ref()[slot as usize].is_none()
                {
                    let mask = menu.disabled_slots();
                    menu.set_disabled_slots(if enabled {
                        mask & !(1 << slot)
                    } else {
                        mask | (1 << slot)
                    });
                    self.set_container_content(Some(&mut menu)).await;
                    drop(menu);
                    let _ = self.send_whole_container_change(server).await;
                    if let Some(pos) = pos {
                        self.world().await.update_comparators(&pos).await;
                    }
                    return Ok(());
                }
            }
            (ids::PLAY_RENAME_ITEM, W::Anvil) => {
                let name = text(&mut input, 50, false)?;
                end(input)?;
                self.menus.local.lock().await.name = Some(name);
            }
            (ids::PLAY_SELECT_TRADE, W::Merchant) => {
                let index = input.get_var_int()?.0;
                end(input)?;
                if index >= 0 {
                    self.choose_trade(&mut **menu, index as usize).await;
                }
            }
            (ids::PLAY_SET_BEACON, W::Beacon) => {
                let primary = if flag(&mut input)? {
                    Some(input.get_var_int()?.0)
                } else {
                    None
                };
                let secondary = if flag(&mut input)? {
                    Some(input.get_var_int()?.0)
                } else {
                    None
                };
                end(input)?;
                if let Some(pos) = pos {
                    self.beacon(&mut **menu, pos, primary, secondary).await;
                }
            }
            _ => return Ok(()),
        }
        self.refresh_special(&mut menu).await;
        self.set_container_content(Some(&mut menu)).await;
        Ok(())
    }
    pub(crate) async fn property(&self, key: i16, value: i16) {
        self.client
            .enqueue_packet(&CSetContainerProperty::new(
                self.window_id().await.into(),
                key,
                value,
            ))
            .await;
    }

    pub(crate) async fn open_trader(&self, server: &Server, entity: i32) {
        let world = self.world().await;
        let Some(target) = world.get_entity_by_id(entity).await else {
            return;
        };
        let uid = target.get_entity().entity_uuid;
        let ai_cfg = &pumpkin_config::advanced_config().mob_ai;
        let trader_uuid = Some(uid);
        let detected = if ai_cfg.villager_professions_and_leveling {
            crate::entity::mob::villager::workstation(&world, target.get_entity().block_pos.load())
                .await
        } else {
            Some(crate::entity::mob::villager::Profession::Farmer)
        };
        let biome = world.villager_origin(target.get_entity()).await;
        let hero = self
            .living_entity
            .get_effect(pumpkin_data::entity::EffectType::HeroOfTheVillage)
            .await
            .map(|e| e.amplifier);
        let (offers, level, xp, uses) = {
            let mut trades = world.villager_trades.lock().await;
            if !trades.available()
                || !target
                    .get_living_entity()
                    .is_some_and(|l| l.health.load() > 0.)
            {
                return;
            }
            let Some(snapshot) =
                trades.get_or_init_villager(uid, detected, biome, self.gameprofile.id, hero)
            else {
                drop(trades);
                world.sync_villager_appearance(target.get_entity()).await;
                return;
            };
            snapshot
        };
        world.sync_villager_appearance(target.get_entity()).await;
        let key = u64::from(server.new_container_id());
        let view = OpenContainer::new_empty_container::<pumpkin_inventory::Merchant>(
            self.entity_id(),
            None,
            None,
        );
        self.world()
            .await
            .open_containers
            .write()
            .await
            .insert(key, view);
        self.open_container.store(Some(key));
        {
            let mut local = self.menus.local.lock().await;
            local.trader = Some(entity);
            local.trader_uuid = trader_uuid;
            local.trade = 0;
            local.uses = uses;
            local.offers = offers;
            local.level = level;
            local.xp = xp;
        }
        self.open_container(server, W::Merchant).await;
        self.send_offers().await;
    }

    async fn send_offers(&self) {
        let (offer_list, uses, level, xp) = {
            let local = self.menus.local.lock().await;
            (
                local.offers.clone(),
                local.uses.clone(),
                local.level.max(1),
                local.xp,
            )
        };
        let offers = offer_list
            .into_iter()
            .enumerate()
            .map(|(i, t)| {
                let used = uses.get(i).copied().unwrap_or(0);
                Offer {
                    payment: VarInt(t.cost.item.id.into()),
                    quantity: VarInt(t.base.into()),
                    components: VarInt(0),
                    result: Slot::from(&t.result),
                    second_payment: t.second.as_ref().map(|s| {
                        (
                            VarInt(s.item.id.into()),
                            VarInt(s.item_count.into()),
                            VarInt(0),
                        )
                    }),
                    disabled: used >= t.limit,
                    uses: used,
                    limit: t.limit,
                    xp: t.xp as i32,
                    special_price: t.special_price,
                    multiplier: t.multiplier,
                    demand: t.demand,
                }
            })
            .collect::<Vec<_>>();
        self.client
            .enqueue_packet(&COffers {
                window: self.window_id().await.into(),
                count: VarInt(offers.len() as i32),
                offers: &offers,
                level: VarInt(i32::from(level)),
                xp: VarInt(xp as i32),
                regular: true,
                restock: pumpkin_config::advanced_config()
                    .gameplay
                    .villager_restock_enabled,
            })
            .await;
    }
    async fn choose_trade(&self, menu: &mut dyn Container, index: usize) {
        let (cost, second) = {
            let mut local = self.menus.local.lock().await;
            let Some(t) = local.offers.get(index).cloned() else {
                return;
            };
            local.trade = index;
            (t.cost, t.second)
        };
        let slots = menu.all_slots();
        let mut inv = self.inventory.lock().await;
        let mut items = inv
            .item_slots()
            .iter()
            .map(|s| s.cloned())
            .collect::<Vec<_>>();
        for input in slots.iter().take(2).filter_map(|s| s.as_ref()) {
            if !super::recipes::insert(&mut items, input.clone()) {
                return;
            }
        }

        let mut gather = |cost: ItemStack| {
            let mut moved = cost.clone();
            moved.item_count = 0;
            for slot in &mut items {
                if let Some(s) = slot
                    && *s == cost
                {
                    let n = s
                        .item_count
                        .min(cost.item.components.max_stack_size - moved.item_count);
                    s.item_count -= n;
                    moved.item_count += n;
                    if s.item_count == 0 {
                        *slot = None;
                    }
                }
            }
            (moved.item_count > 0).then_some(moved)
        };
        let primary = gather(cost);
        let payment = second.and_then(gather);
        for (dest, src) in inv.iter_items_mut().zip(items) {
            *dest = src;
        }
        *slots[0] = primary;
        *slots[1] = payment;
    }
    pub(super) async fn refresh_special(&self, menu: &mut Box<dyn Container>) {
        match *menu.window_type() {
            W::Stonecutter | W::Loom => {
                let selected = self
                    .menus
                    .local
                    .lock()
                    .await
                    .selection
                    .refresh(&mut **menu, None);
                self.property(0, selected).await;
            }
            W::Anvil | W::Grindstone => {
                let grind = *menu.window_type() == W::Grindstone;
                let name = self.menus.local.lock().await.name.clone();
                let slots = menu.all_slots();
                let creative = self.gamemode.load() == GameMode::Creative;
                let plan = crate::entity::enchanting::repair(
                    &slots,
                    grind,
                    creative,
                    rename(name.as_deref()),
                );
                let cost = plan.as_ref().map_or(0, |p| p.levels);
                let cap = pumpkin_config::advanced_config()
                    .gameplay
                    .anvil_max_level_cap;
                *slots[2] = plan
                    .filter(|p| creative || cap == 0 || p.levels < cap)
                    .map(|p| p.item);
                if !grind {
                    self.property(0, cost).await;
                }
            }
            W::Merchant => {
                let mut state = self.menus.local.lock().await;
                let mut changed = false;
                if let Some(uid) = state.trader_uuid {
                    let world = self.world().await;
                    let hero = self
                        .living_entity
                        .get_effect(pumpkin_data::entity::EffectType::HeroOfTheVillage)
                        .await
                        .map(|e| e.amplifier);
                    if let Some((offers, level, xp, uses)) = world
                        .villager_trades
                        .lock()
                        .await
                        .view(uid, self.gameprofile.id, hero)
                        && (state.uses != uses
                            || state.xp != xp
                            || state.offers.len() != offers.len()
                            || state.offers.iter().zip(&offers).any(|(a, b)| !a.same_as(b)))
                    {
                        state.uses = uses;
                        state.xp = xp;
                        state.level = level;
                        state.offers = offers;
                        changed = true;
                    }
                }
                let slots = menu.all_slots();
                *slots[2] = trade_result(&slots, &state);
                drop(state);
                if changed {
                    self.send_offers().await;
                }
            }
            W::Crafter3x3 => {
                for i in 0..9 {
                    self.property(i, ((menu.disabled_slots() >> i) & 1) as i16)
                        .await;
                }
                let slots = menu.all_slots();
                let grid =
                    std::array::from_fn(|r| std::array::from_fn(|c| slots[r * 3 + c].as_ref()));
                *slots[9] = pumpkin_inventory::crafting::check_if_matches_crafting(grid);
            }
            _ => {}
        }
    }
    // Let the normal handler process unrestricted inventory and input clicks.
    pub(super) async fn furnace_click(
        &self,
        menu: &mut Box<dyn Container>,
        kind: &str,
        click: &Click,
    ) -> bool {
        use crate::block::blocks::furnace::{accepts_fuel, fuel_ticks};
        use pumpkin_inventory::container_click::{DropType, MouseClick};
        let Target::Normal(index) = click.slot else {
            return false;
        };
        let slots = menu.all_slots();
        match &click.click_type {
            ClickType::ShiftClick => {
                let mut inv = self.inventory.lock().await;
                let mut items = inv
                    .item_slots()
                    .iter()
                    .map(|s| s.cloned())
                    .collect::<Vec<_>>();
                if index < 3 {
                    if let Some(stack) = slots[index].as_mut() {
                        super::recipes::move_into(&mut items, stack);
                        if stack.item_count == 0 {
                            *slots[index] = None;
                        }
                    }
                } else {
                    let src = index - 3;
                    if let Some(mut stack) = items[src].take() {
                        if super::recipes::cooking_recipe(kind, stack.item.id).is_some() {
                            super::recipes::move_into(std::slice::from_mut(slots[0]), &mut stack);
                        } else if fuel_ticks(stack.item.registry_key) > 0 {
                            super::recipes::move_into(std::slice::from_mut(slots[1]), &mut stack);
                        } else {
                            let range = if src < 27 { 27..36 } else { 0..27 };
                            super::recipes::move_into(&mut items[range], &mut stack);
                        }
                        items[src] = (stack.item_count > 0).then_some(stack);
                    }
                }
                for (slot, item) in inv.iter_items_mut().zip(items) {
                    *slot = item;
                }
                true
            }
            ClickType::MouseDrag { .. } if index == 1 || index == 2 => true,
            ClickType::KeyClick(key) if index == 1 || index == 2 => {
                let mut inv = self.inventory.lock().await;
                let key = key_slot(key);
                if let Ok(other) = inv.get_slot(key)
                    && other.as_ref().is_none_or(|s| index == 1 && accepts_fuel(s))
                {
                    std::mem::swap(other, slots[index]);
                    self.sync_inventory_slot(&mut inv, key).await;
                }
                true
            }
            ClickType::MouseClick(_) if index == 1 => {
                self.carried_item.lock().await.as_ref().is_some_and(|s| {
                    !accepts_fuel(s)
                        || (s.item.id == Item::BUCKET.id
                            && slots[1]
                                .as_ref()
                                .is_some_and(|fuel| fuel.item.id == Item::BUCKET.id))
                })
            }
            ClickType::MouseClick(button) if index == 2 => {
                let mut cursor = self.carried_item.lock().await;
                if let Some(stack) = slots[2].as_mut() {
                    let take = if *button == MouseClick::Right && cursor.is_none() {
                        stack.item_count.div_ceil(2)
                    } else {
                        stack.item_count
                    };
                    let target = cursor.get_or_insert_with(|| ItemStack {
                        item_count: 0,
                        ..stack.clone()
                    });
                    if target == stack {
                        let n = take.min(
                            stack
                                .item
                                .components
                                .max_stack_size
                                .saturating_sub(target.item_count),
                        );
                        target.item_count += n;
                        stack.item_count -= n;
                        if stack.item_count == 0 {
                            *slots[2] = None;
                        }
                    }
                }
                true
            }
            ClickType::DropType(mode) if index == 2 => {
                self.drop_from_slot(slots[2], matches!(mode, DropType::FullStack))
                    .await;
                true
            }
            _ => false,
        }
    }

    pub(crate) async fn workstation_button(&self, server: &Server, button: i32) -> bool {
        let Some(view) = self.get_open_container(server).await else {
            return false;
        };
        let mut menu = view.lock().await;
        let kind = *menu.window_type();
        if kind == W::Lectern {
            let book = menu.all_slots_ref()[0].cloned();
            drop(menu);
            if let Some(book) = book {
                self.lectern_button(server, button, &book).await;
            }
            return true;
        }
        if !matches!(kind, W::Stonecutter | W::Loom) {
            return false;
        }
        let selected = self
            .menus
            .local
            .lock()
            .await
            .selection
            .refresh(&mut **menu, Some(button as usize));
        self.property(0, selected).await;
        self.set_container_content(Some(&mut menu)).await;
        true
    }
    pub(super) async fn special_click(
        &self,
        menu: &mut Box<dyn Container>,
        click: &Click,
        used: &mut bool,
    ) -> bool {
        let kind = *menu.window_type();
        if !matches!(
            kind,
            W::Stonecutter
                | W::Loom
                | W::Grindstone
                | W::Anvil
                | W::Merchant
                | W::Crafter3x3
                | W::Beacon
        ) {
            return false;
        }
        let cutting = matches!(kind, W::Stonecutter | W::Loom);
        let result_index = match kind {
            W::Stonecutter => 1,
            W::Loom => 3,
            _ => 2,
        };
        let output = (cutting || matches!(kind, W::Merchant | W::Grindstone | W::Anvil))
            && matches!(click.slot,Target::Normal(i) if i==result_index);
        if cutting
            && let Target::Normal(i) = click.slot
            && i < result_index
        {
            let invalid = match &click.click_type {
                ClickType::MouseClick(_) => self
                    .carried_item
                    .lock()
                    .await
                    .as_ref()
                    .is_some_and(|s| !super::cutting::accepts(kind, i, s)),
                ClickType::KeyClick(key) => self
                    .inventory
                    .lock()
                    .await
                    .get_slot(key_slot(key))
                    .is_ok_and(|s| {
                        s.as_ref()
                            .is_some_and(|s| !super::cutting::accepts(kind, i, s))
                    }),
                _ => false,
            };
            if invalid {
                return true;
            }
        }
        if !matches!(click.click_type, ClickType::MouseClick(_)) && !output {
            let size = menu.all_slots_ref().len();
            // The lower 36 slots belong to the player. Never route quick moves
            // into payment or preview slots via the generic container handler.
            if let Target::Normal(index) = click.slot
                && index >= size
            {
                if matches!(click.click_type, ClickType::ShiftClick) {
                    let mut inv = self.inventory.lock().await;
                    let mut items = inv
                        .item_slots()
                        .iter()
                        .map(|s| s.cloned())
                        .collect::<Vec<_>>();
                    let src = index - size;
                    if let Some(mut stack) = items[src].take() {
                        let mut inserted = false;
                        if cutting {
                            let slots = menu.all_slots();
                            for (i, slot) in slots.into_iter().take(result_index).enumerate() {
                                if !super::cutting::accepts(kind, i, &stack) {
                                    continue;
                                }
                                // Each input type has one destination. Leave any excess at the source.
                                let before = stack.item_count;
                                super::recipes::move_into(std::slice::from_mut(slot), &mut stack);
                                inserted = stack.item_count < before;
                                break;
                            }
                        } else if matches!(kind, W::Anvil | W::Grindstone) {
                            let slots = menu.all_slots();
                            if let Some(target) = slots.iter().take(2).position(|s| s.is_none()) {
                                *slots[target] = Some(stack.clone());
                                stack.item_count = 0;
                                inserted = true;
                            }
                        }
                        if !inserted {
                            let range = if src < 27 { 27..36 } else { 0..27 };
                            super::recipes::move_into(&mut items[range], &mut stack);
                        }
                        items[src] = (stack.item_count > 0).then_some(stack);
                        for (slot, item) in inv.iter_items_mut().zip(items) {
                            *slot = item;
                        }
                    }
                    drop(inv);
                    self.refresh_special(menu).await;
                    return true;
                }
                return false;
            }
            if let Target::Normal(index) = click.slot {
                if kind == W::Crafter3x3
                    && (index == 9 || menu.disabled_slots() & (1 << index) != 0)
                {
                    return true;
                }
                if matches!(click.click_type, ClickType::ShiftClick) {
                    return false;
                }
                if let ClickType::KeyClick(ref key) = click.click_type {
                    if kind == W::Beacon {
                        let mut inv = self.inventory.lock().await;
                        let index = key_slot(key);
                        if let Ok(hotbar) = inv.get_slot(index)
                            && hotbar.as_ref().is_none_or(payment)
                        {
                            std::mem::swap(hotbar, menu.all_slots()[0]);
                            self.sync_inventory_slot(&mut inv, index).await;
                        }
                        return true;
                    }
                    return false;
                }
            }
            return !matches!(
                click.click_type,
                ClickType::MouseDrag {
                    drag_state: pumpkin_inventory::container_click::MouseDragState::Start(_)
                        | pumpkin_inventory::container_click::MouseDragState::End
                }
            );
        }
        let Target::Normal(slot) = click.slot else {
            return false;
        };
        if kind == W::Crafter3x3 {
            return slot == 9 || (slot < 9 && menu.disabled_slots() & (1 << slot) != 0);
        }
        if kind == W::Beacon {
            if slot != 0 {
                return false;
            }
            let mut cursor = self.carried_item.lock().await;
            let slots = menu.all_slots();
            if let Some(stack) = cursor.as_mut() {
                let single = ItemStack {
                    item_count: 1,
                    ..stack.clone()
                };
                if slots[0].is_none() && payment(&single) && stack.item_count > 0 {
                    *slots[0] = Some(single);
                    stack.item_count -= 1;
                    if stack.item_count == 0 {
                        *cursor = None;
                    }
                }
            } else {
                *cursor = slots[0].take();
            }
            return true;
        }
        if slot != result_index {
            return false;
        }
        if !matches!(
            click.click_type,
            ClickType::MouseClick(_) | ClickType::ShiftClick | ClickType::KeyClick(_)
        ) {
            return true;
        }
        // Keep the displayed quote until record_trade validates it under the shared lock.
        if kind != W::Merchant || menu.all_slots()[result_index].is_none() {
            self.refresh_special(menu).await;
            if kind == W::Merchant {
                return true;
            }
        }
        let slots = menu.all_slots();
        let Some(mut result) = slots[result_index].clone() else {
            return true;
        };
        let mut promoted = None;
        if kind == W::Merchant {
            let (Some(id), Some(uuid)) = ({
                let local = self.menus.local.lock().await;
                (local.trader, local.trader_uuid)
            }) else {
                return true;
            };
            let Some(target) = self.world().await.get_entity_by_id(id).await else {
                return true;
            };
            if target.get_entity().entity_uuid != uuid
                || !target
                    .get_living_entity()
                    .is_some_and(|l| l.health.load() > 0.0)
                || target
                    .get_entity()
                    .bounding_box
                    .load()
                    .squared_magnitude(self.living_entity.entity.pos.load())
                    > 25.
            {
                return true;
            }
        }
        // Reserve a destination under the inventory lock before paying or consuming inputs.
        let mut inv = self.inventory.lock().await;
        let mut cursor = self.carried_item.lock().await;
        let mut items = None;
        let mut target = None;
        let mut crafts = 1u8;
        match &click.click_type {
            ClickType::ShiftClick => {
                let mut next = inv
                    .item_slots()
                    .iter()
                    .map(|s| s.cloned())
                    .collect::<Vec<_>>();
                if !super::recipes::insert(&mut next, result.clone()) {
                    return true;
                }
                if cutting {
                    let max = slots[..if kind == W::Loom { 2 } else { 1 }]
                        .iter()
                        .map(|s| s.as_ref().map_or(0, |s| s.item_count))
                        .min()
                        .unwrap_or(0);
                    while crafts < max {
                        // A failed insert can move a partial stack. Commit only complete crafts.
                        let mut candidate = next.clone();
                        if !super::recipes::insert(&mut candidate, result.clone()) {
                            break;
                        }
                        next = candidate;
                        crafts += 1;
                    }
                }
                items = Some(next);
            }
            ClickType::KeyClick(key) => {
                let index = key_slot(key);
                if !inv.get_slot(index).is_ok_and(|s| s.is_none()) {
                    return true;
                }
                target = Some(index);
            }
            ClickType::MouseClick(_) if cursor.is_none() => {}
            ClickType::MouseClick(_) if cutting => {
                let Some(existing) = cursor.as_ref().filter(|s| **s == result) else {
                    return true;
                };
                let Some(count) = result
                    .item_count
                    .checked_add(existing.item_count)
                    .filter(|&n| n <= result.item.components.max_stack_size)
                else {
                    return true;
                };
                result.item_count = count;
            }
            _ => return true,
        }
        let mut refund = 0;
        if cutting {
            for i in 0..if kind == W::Loom { 2 } else { 1 } {
                if let Some(stack) = slots[i].as_mut() {
                    stack.item_count -= crafts;
                    if stack.item_count == 0 {
                        *slots[i] = None;
                    }
                }
            }
        } else if matches!(kind, W::Anvil | W::Grindstone) {
            let creative = self.gamemode.load() == GameMode::Creative;
            let mut local = self.menus.local.lock().await;
            let Some(plan) = crate::entity::enchanting::repair(
                &slots,
                kind == W::Grindstone,
                creative,
                rename(local.name.as_deref()),
            ) else {
                return true;
            };
            // The reserved destination must still match the recomputed output, including count.
            if plan.item != result || plan.item.item_count != result.item_count {
                return true;
            }
            if !creative && plan.levels > 0 {
                let cap = pumpkin_config::advanced_config()
                    .gameplay
                    .anvil_max_level_cap;
                if (cap > 0 && plan.levels >= cap)
                    || self.experience_level.load(Relaxed) < i32::from(plan.levels)
                {
                    return true;
                }
                self.add_experience_levels(-i32::from(plan.levels)).await;
                *used = true;
            }
            refund = plan.refund;
            *slots[0] = None;
            if let Some(s) = slots[1].as_mut() {
                s.item_count -= plan.consume;
                if s.item_count == 0 {
                    *slots[1] = None;
                }
            }
            local.name = None;
        } else {
            let mut state = self.menus.local.lock().await;
            let i = state.trade;
            let Some(trade) = state.offers.get(i).cloned() else {
                return true;
            };
            if !trade.accepts(&slots)
                || result != trade.result
                || result.item_count != trade.result.item_count
            {
                return true;
            }
            let Some(uid) = state.trader_uuid else {
                return true;
            };
            let world = self.world().await;
            let hero = self
                .living_entity
                .get_effect(pumpkin_data::entity::EffectType::HeroOfTheVillage)
                .await
                .map(|e| e.amplifier);
            let mut shared = world.villager_trades.lock().await;
            let Some((offers, level, xp, uses)) =
                shared.record_trade(uid, self.gameprofile.id, hero, i, &trade)
            else {
                drop(shared);
                drop(state);
                drop(cursor);
                drop(inv);
                drop(slots);
                self.refresh_special(menu).await;
                return true;
            };
            if state.level != level {
                promoted = state.trader.map(|id| (id, uid));
            }
            state.offers = offers;
            state.level = level;
            state.xp = xp;
            state.uses = uses;
            for (idx, payment) in std::iter::once(&trade.cost)
                .chain(trade.second.as_ref())
                .enumerate()
            {
                let input = slots[idx].as_mut().expect("validated merchant input");
                input.item_count -= payment.item_count;
                if input.item_count == 0 {
                    *slots[idx] = None;
                }
            }
        }
        if let Some(next) = items {
            for (slot, item) in inv.iter_items_mut().zip(next) {
                *slot = item;
            }
        } else if let Some(index) = target {
            *inv.get_slot(index)
                .expect("validated hotbar or offhand slot") = Some(result);
            self.sync_inventory_slot(&mut inv, index).await;
        } else {
            *cursor = Some(result);
        }
        drop(cursor);
        drop(inv);
        drop(slots);
        if refund > 0 {
            use rand::Rng;
            let half = (refund as u32).div_ceil(2);
            let amount = half + rand::thread_rng().gen_range(0..half);
            crate::entity::experience_orb::ExperienceOrbEntity::spawn(
                &self.world().await,
                self.position(),
                amount,
            )
            .await;
        }
        if kind == W::Merchant {
            self.advancement_event("villager_trade", &self.position().y.to_string())
                .await;
            use rand::Rng;
            let amount = rand::thread_rng().gen_range(1..=6);
            crate::entity::experience_orb::ExperienceOrbEntity::spawn(
                &self.world().await,
                self.position(),
                amount,
            )
            .await;
            if let Some((id, uid)) = promoted {
                let world = self.world().await;
                if let Some(target) = world.get_entity_by_id(id).await
                    && target.get_entity().entity_uuid == uid
                {
                    world.sync_villager_appearance(target.get_entity()).await;
                }
            }
            self.send_offers().await;
        }
        self.refresh_special(menu).await;
        true
    }

    async fn beacon_level(&self, pos: BlockPos) -> i16 {
        self.world().await.beacon_pyramid_level(pos).await
    }
    pub(super) async fn show_beacon(&self, _server: &Server) {
        let Some(key) = self.open_container.load() else {
            return;
        };
        let pos = self
            .world()
            .await
            .open_containers
            .read()
            .await
            .get(&key)
            .and_then(|v| v.get_location());
        if let Some(pos) = pos {
            let world = self.world().await;
            self.property(0, world.beacon_pyramid_level(pos).await)
                .await;
            if let Some(active) = world.get_beacon(&pos) {
                self.property(1, active.primary as i16).await;
                self.property(2, active.secondary.unwrap_or(-1) as i16)
                    .await;
            }
        }
    }
    async fn beacon(
        &self,
        menu: &mut dyn Container,
        pos: BlockPos,
        primary: Option<i32>,
        secondary: Option<i32>,
    ) {
        let Some(id) = primary else {
            return;
        };
        if !menu.all_slots_ref()[0].is_some_and(payment) {
            return;
        }
        let level = self.beacon_level(pos).await;
        let Some((kind, _)) = [
            (Effect::Speed, 1),
            (Effect::Haste, 1),
            (Effect::JumpBoost, 2),
            (Effect::Resistance, 2),
            (Effect::Strength, 3),
        ]
        .into_iter()
        .find(|(effect, min)| *effect as i32 == id && level >= *min) else {
            return;
        };
        if secondary.is_some_and(|other| {
            level != 4 || (other != id && other != Effect::Regeneration as i32)
        }) {
            return;
        }
        *menu.all_slots()[0] = None;
        let world = self.world().await;
        world.set_beacon(pos, id, secondary);
        self.advancement_event("construct_beacon", &level.to_string())
            .await;
        let duration = 180 + i32::from(level) * 40;
        self.receive_effect(kind, duration, u8::from(secondary == Some(id)), 1.)
            .await;
        if secondary == Some(Effect::Regeneration as i32) {
            self.receive_effect(Effect::Regeneration, duration, 0, 1.)
                .await;
        }
        self.property(1, id as i16).await;
        self.property(2, secondary.unwrap_or(-1) as i16).await;
    }
}
fn key_slot(key: &pumpkin_inventory::container_click::KeyClick) -> usize {
    use pumpkin_inventory::container_click::KeyClick;
    match key {
        KeyClick::Slot(i) => 36 + usize::from(*i),
        KeyClick::Offhand => 45,
    }
}
fn payment(s: &ItemStack) -> bool {
    s.item_count == 1
        && matches!(
            s.item.registry_key,
            "iron_ingot" | "gold_ingot" | "emerald" | "diamond" | "netherite_ingot"
        )
}
fn rename(name: Option<&str>) -> Option<Vec<u8>> {
    name.map(|s| {
        if s.trim().is_empty() {
            vec![]
        } else {
            plain_text(s)
        }
    })
}
fn trade_result(slots: &[&mut Option<ItemStack>], state: &Local) -> Option<ItemStack> {
    let trade = state.offers.get(state.trade)?;
    let used = *state.uses.get(state.trade)?;
    (used < trade.limit && trade.accepts(slots)).then(|| trade.result.clone())
}
