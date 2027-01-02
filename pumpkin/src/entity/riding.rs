use super::{
    Entity,
    animals::{Animal, horse, llama, llama_columns, steerable},
    mob::{self, MobEntity},
    player::Player,
};
use crate::{block::fixtures::prop, server::Server};
use pumpkin_data::{
    block::Block,
    entity::{EntityStatus, EntityType},
    item::Item,
    screen::WindowType,
};
use pumpkin_inventory::{Chest, Container, Hopper, OpenContainer};
use pumpkin_protocol::client::play::{CPassengers, EquipmentSlot, MetaDataType, Metadata};
use pumpkin_util::{
    GameMode,
    math::{position::BlockPos, vector2::Vector2, vector3::Vector3},
};
use pumpkin_world::{
    block::registry::{
        collision_shapes, get_block_by_state_id, get_block_id_by_state_id, get_state_by_state_id,
    },
    coordinates::ChunkRelativeBlockCoordinates,
    item::ItemStack,
};
use std::sync::{Arc, atomic::Ordering::Relaxed};
use tokio::sync::Mutex;
type Storage = Arc<Mutex<Box<dyn Container>>>;
#[derive(Default)]
pub struct Ride {
    pub seats: Vec<i32>,
    pub armor: Option<ItemStack>,
    pub storage: Option<Storage>,
    pub velocity: (f64, f64),
    vy: f64,
    fall_distance: f32,
    fall_impact: f64,
    pub ticks: u32,
    pub last_move: Option<(i32, Vector3<f64>)>,
    pub fuel: u32,
    pub(crate) tnt_fuse: Option<u32>,
    fuse_announced: bool,
    jumping: bool,
    pub(crate) boost_ticks: u32,
    pub(crate) boost_total: u32,
}
pub fn boat(n: &str) -> bool {
    n.ends_with("_boat") || n.ends_with("_raft")
}
pub fn vehicle(n: &str) -> bool {
    boat(n) || n.ends_with("minecart")
}
fn cargo(n: &str) -> bool {
    n.contains("chest") || n == "hopper_minecart"
}
async fn sync_storage_viewers(_server: &Server, world: &crate::world::World, storage: &Storage) {
    let viewers: Vec<(u64, i32)> = {
        let views = world.open_containers.read().await;
        views
            .iter()
            .filter(|(_, v)| Arc::ptr_eq(&v.contents(), storage))
            .flat_map(|(&cid, v)| v.all_player_ids().into_iter().map(move |pid| (cid, pid)))
            .collect()
    };
    for (cid, pid) in viewers {
        if let Some(player) = world.get_player_by_id(pid).await {
            player.sync_shared_menu(world, cid, storage).await;
        }
    }
}
impl Ride {
    pub(super) fn replay_fuse(&self) -> bool {
        self.fuse_announced && self.tnt_fuse.is_some_and(|left| left > 0)
    }
    pub fn packet(&self, id: i32) -> CPassengers {
        CPassengers {
            vehicle: id.into(),
            count: (self.seats.len() as i32).into(),
            ids: self.seats.iter().copied().map(Into::into).collect(),
        }
    }
    async fn sync(&self, e: &Entity) {
        e.world
            .read()
            .await
            .broadcast_packet_all(&self.packet(e.entity_id))
            .await;
    }
    pub(crate) fn menu(&mut self, name: &str, chest: bool) -> Storage {
        self.storage
            .get_or_insert_with(|| {
                let menu: Box<dyn Container> = if horse(name) {
                    Box::new(pumpkin_inventory::HorseMenu::new(name == "horse", chest))
                } else if llama(name) {
                    Box::new(pumpkin_inventory::HorseMenu::llama(if chest {
                        3
                    } else {
                        0
                    }))
                } else if name == "hopper_minecart" {
                    Box::<Hopper>::default()
                } else {
                    Box::<Chest>::default()
                };
                Arc::new(Mutex::new(menu))
            })
            .clone()
    }
    pub(crate) fn menu_for(&mut self, e: &Entity, chest: bool) -> Storage {
        let name = e.entity_type.resource_name;
        if llama(name) {
            let cols = if chest { llama_columns(e) } else { 0 };
            return self
                .storage
                .get_or_insert_with(|| {
                    let menu: Box<dyn Container> =
                        Box::new(pumpkin_inventory::HorseMenu::llama(cols));
                    Arc::new(Mutex::new(menu))
                })
                .clone();
        }
        self.menu(name, chest)
    }
    async fn open(&mut self, p: &Player, server: &Server, e: &Entity, chest: bool) {
        if p.open_container.load().is_some() {
            return;
        }
        let name = e.entity_type.resource_name;
        let hopper = name == "hopper_minecart";
        let storage = self.menu_for(e, chest);
        let id = u64::from(server.new_container_id());
        p.world().await.open_containers.write().await.insert(
            id,
            OpenContainer::vehicle(p.entity_id(), storage.clone(), e.entity_uuid.into_bytes()),
        );
        p.open_container.store(Some(id));
        if horse(name) || llama(name) {
            let mut menu = storage.lock().await;
            let mut inv = p.inventory().lock().await;
            inv.increment_state_id();
            inv.total_opened_containers = inv.total_opened_containers % 100 + 1;
            let cols = if !chest {
                0
            } else if llama(name) {
                i32::from(llama_columns(e))
            } else {
                5
            };
            p.client
                .enqueue_packet(&pumpkin_protocol::client::play::CHorseScreen {
                    window: inv.total_opened_containers.into(),
                    columns: cols.into(),
                    entity: e.entity_id,
                })
                .await;
            drop(inv);
            p.set_container_content(Some(&mut *menu)).await;
            return;
        }
        p.open_container(
            server,
            if hopper {
                WindowType::Hopper
            } else {
                WindowType::Generic9x3
            },
        )
        .await;
    }
}
impl Player {
    pub async fn place_vehicle(&self, slot: usize, s: &ItemStack, clicked: Option<BlockPos>) {
        if matches!(
            self.gamemode.load(),
            GameMode::Adventure | GameMode::Spectator
        ) {
            return;
        }
        let n = s.item.registry_key;
        if !pumpkin_config::advanced_config().minecarts.enabled(n) {
            return;
        }
        let Some(kind) = EntityType::from_name(n) else {
            return;
        };
        let w = self.world().await;
        let e = &self.living_entity.entity;
        let mut pos = None;
        if boat(n) {
            let yaw = f64::from(e.yaw.load()).to_radians();
            let pitch = f64::from(e.pitch.load()).to_radians();
            for step in 1..=50 {
                let d = step as f64 / 10.;
                let p = self.position().add_raw(
                    -yaw.sin() * pitch.cos() * d,
                    1.62 - pitch.sin() * d,
                    yaw.cos() * pitch.cos() * d,
                );
                let at = BlockPos::floored(p.x, p.y, p.z);
                let Ok((b, state)) = w.get_block_and_block_state(&at).await else {
                    return;
                };
                if b.name == "water" || !state.collision_shapes.is_empty() {
                    pos = Some(Vector3::new(
                        p.x,
                        at.0.y as f64 + if b.name == "water" { 0.9 } else { 1. },
                        p.z,
                    ));
                    break;
                }
            }
        } else if let Some(at) = clicked {
            if let Ok((b, state)) = w.get_block_and_block_state(&at).await
                && b.name.ends_with("rail")
            {
                pos = Some(at.0.to_f64().add_raw(
                    0.5,
                    if prop(&b, state.id, "shape").starts_with("ascending") {
                        0.5625
                    } else {
                        0.0625
                    },
                    0.5,
                ));
            }
        }
        let Some(pos) = pos else {
            return;
        };
        if !w
            .get_block_state(&BlockPos::floored(pos.x, pos.y + 0.2, pos.z))
            .await
            .is_ok_and(|s| s.collision_shapes.is_empty())
        {
            return;
        }
        if w.entities.read().await.values().any(|t| {
            vehicle(t.get_entity().entity_type.resource_name)
                && t.get_entity().pos.load().squared_distance_to_vec(pos) < 0.81
        }) {
            return;
        }
        if let Some(paid) = self.debit_one(slot, s, None).await
            && !spawn_vehicle(&w, kind, pos, e.yaw.load()).await
            && paid
        {
            self.refund_placement(slot, s).await;
        }
    }
    pub async fn dismount(&self) {
        let id = self.riding.swap(-1, Relaxed);
        if id < 0 {
            return;
        }
        let world = self.world().await;
        if let Some(t) = world.get_entity_by_id(id).await
            && let Some(m) = t.mob()
        {
            let mut ride = m.ride.lock().await;
            ride.seats.retain(|v| *v != self.entity_id());
            m.has_riders.store(!ride.seats.is_empty(), Relaxed);
            ride.sync(t.get_entity()).await;
        }
    }
    pub async fn cargo_menu(&self, server: &Server) {
        let id = self.riding.load(Relaxed);
        if id < 0 {
            return;
        }
        if let Some(t) = self.world().await.get_entity_by_id(id).await
            && let Some(m) = t.mob()
        {
            let name = t.get_entity().entity_type.resource_name;
            let a = m.animal.lock().await;
            if cargo(name) || ((horse(name) || llama(name)) && a.owner.is_some()) {
                m.ride
                    .lock()
                    .await
                    .open(self, server, t.get_entity(), a.chest)
                    .await;
            }
        }
    }
    pub async fn mount_or_equip(
        &self,
        server: &Server,
        m: &MobEntity,
        a: &mut Animal,
        held: Option<(usize, ItemStack)>,
    ) {
        let e = &m.living_entity.entity;
        let n = e.entity_type.resource_name;
        if a.age < 0 || m.living_entity.health.load() <= 0. {
            return;
        }
        let mut ride = m.ride.lock().await;
        let sneak = self.living_entity.entity.sneaking.load(Relaxed);
        if horse(n) {
            if sneak && a.owner.is_some() {
                ride.open(self, server, e, a.chest).await;
                return;
            }
            if let Some((slot, s)) = held {
                let k = s.item.registry_key;
                if matches!(k, "sugar" | "wheat" | "apple" | "hay_block") {
                    if self.consume_one(slot, &s, None).await {
                        a.temper = a.temper.saturating_add(5).min(100);
                        m.living_entity.heal(3.).await;
                    }
                    return;
                }
                if a.owner.is_none() {
                    return;
                }
                if k == "saddle" || (n == "horse" && k.ends_with("_horse_armor")) {
                    let storage = ride.menu(n, a.chest);
                    let mut menu = storage.lock().await;
                    let idx = usize::from(k != "saddle");
                    let equipped = if menu.all_slots_ref()[idx].is_none()
                        && self.consume_one(slot, &s, None).await
                    {
                        *menu.all_slots()[idx] = Some(ItemStack { item_count: 1, ..s });
                        true
                    } else {
                        false
                    };
                    drop(menu);
                    drop(ride);
                    if equipped {
                        let world = self.world().await;
                        sync_storage_viewers(server, &world, &storage).await;
                    }
                    return;
                }
                if matches!(n, "donkey" | "mule") && k == "chest" && !a.chest {
                    let old = ride.menu(n, false);
                    if self
                        .world()
                        .await
                        .open_containers
                        .read()
                        .await
                        .values()
                        .any(|v| Arc::ptr_eq(&v.contents(), &old))
                    {
                        return;
                    }
                    if !self.consume_one(slot, &s, None).await {
                        return;
                    }
                    let mut expanded = pumpkin_inventory::HorseMenu::new(false, true);
                    *expanded.all_slots()[0] = old.lock().await.all_slots()[0].take();
                    ride.storage = Some(Arc::new(Mutex::new(Box::new(expanded))));
                    a.chest = true;
                    a.gear[1] = Some(ItemStack::new(1, Item::CHEST));
                    e.send_meta_data(&[Metadata::new(18, MetaDataType::Boolean, true)])
                        .await;
                    return;
                }
            }
        } else if llama(n) {
            if sneak && a.owner.is_some() {
                ride.open(self, server, e, a.chest).await;
                return;
            }
            if let Some((slot, s)) = held {
                let k = s.item.registry_key;
                if matches!(k, "wheat" | "hay_block") {
                    if self.consume_one(slot, &s, None).await {
                        a.temper = a.temper.saturating_add(6).min(100);
                        m.living_entity
                            .heal(if k == "hay_block" { 10. } else { 2. })
                            .await;
                    }
                    return;
                }
                if a.owner.is_none() {
                    return;
                }
                if k == "chest" && !a.chest {
                    let old = ride.menu_for(e, false);
                    if self
                        .world()
                        .await
                        .open_containers
                        .read()
                        .await
                        .values()
                        .any(|v| Arc::ptr_eq(&v.contents(), &old))
                    {
                        return;
                    }
                    if !self.consume_one(slot, &s, None).await {
                        return;
                    }
                    let cols = llama_columns(e);
                    let mut expanded = pumpkin_inventory::HorseMenu::llama(cols);
                    *expanded.all_slots()[1] = old.lock().await.all_slots()[1].take();
                    ride.storage = Some(Arc::new(Mutex::new(Box::new(expanded))));
                    a.chest = true;
                    a.gear[1] = Some(ItemStack::new(1, Item::CHEST));
                    e.send_meta_data(&[Metadata::new(18, MetaDataType::Boolean, true)])
                        .await;
                    e.send_meta_data(&[Metadata::new(
                        19,
                        MetaDataType::Integer,
                        pumpkin_protocol::codec::var_int::VarInt(i32::from(cols)),
                    )])
                    .await;
                    e.play_sound(pumpkin_data::sound::Sound::EntityLlamaChest)
                        .await;
                    return;
                }
                if k.ends_with("_carpet") {
                    let storage = ride.menu_for(e, a.chest);
                    let mut menu = storage.lock().await;
                    let equipped = if menu.all_slots_ref()[1].is_none()
                        && self.consume_one(slot, &s, None).await
                    {
                        *menu.all_slots()[1] = Some(ItemStack { item_count: 1, ..s });
                        true
                    } else {
                        false
                    };
                    drop(menu);
                    drop(ride);
                    if equipped {
                        let world = self.world().await;
                        sync_storage_viewers(server, &world, &storage).await;
                    }
                    return;
                }
            }
        } else if steerable(n) {
            if !a.saddle {
                return;
            }
        } else if n == "furnace_minecart" {
            if let Some((slot, s)) = held
                && matches!(s.item.registry_key, "coal" | "charcoal")
                && ride.fuel < 28800
                && self.consume_one(slot, &s, None).await
            {
                ride.fuel += 3600;
                let pos = e.pos.load();
                let p = self.position();
                ride.velocity = ((pos.x - p.x) * 0.1, (pos.z - p.z) * 0.1);
            }
            return;
        }
        if (cargo(n) || (a.chest && !llama(n)))
            && (sneak || n.ends_with("minecart") || !ride.seats.is_empty())
        {
            ride.open(self, server, e, a.chest).await;
            return;
        }
        if n.ends_with("minecart") && n != "minecart" {
            return;
        }
        if ride.seats.len() >= if boat(n) && !cargo(n) { 2 } else { 1 } {
            return;
        }
        if self
            .riding
            .compare_exchange(-1, e.entity_id, Relaxed, Relaxed)
            .is_err()
        {
            return;
        }
        ride.seats.push(self.entity_id());
        m.has_riders.store(true, Relaxed);
        ride.ticks = 0;
        ride.jumping = false;
        ride.last_move = None;
        ride.sync(e).await;
    }
}
pub(crate) async fn horse_flags(e: &Entity, a: &Animal) {
    e.send_meta_data(&[Metadata::new(
        17,
        MetaDataType::Byte,
        (if a.owner.is_some() { 2i8 } else { 0 }) | if a.saddle { 4 } else { 0 },
    )])
    .await;
}

impl Player {
    async fn correct_vehicle(&self, e: &Entity) {
        self.client
            .enqueue_packet(
                &pumpkin_protocol::client::play::tracking::CVehicleCorrection {
                    position: super::sync::coords(e.pos.load()),
                    yaw: e.yaw.load(),
                    pitch: e.pitch.load(),
                },
            )
            .await;
    }
    pub(crate) async fn horse_jump(&self, charge: Option<i32>) {
        let id = self.riding.load(Relaxed);
        if id < 0 || self.gamemode.load() == GameMode::Spectator {
            return;
        }
        let world = self.world().await;
        let Some(target) = world.get_entity_by_id(id).await else {
            return;
        };
        let e = target.get_entity();
        let Some(m) = target.mob() else {
            return;
        };
        if !horse(e.entity_type.resource_name) || !m.animal.lock().await.saddle {
            return;
        }
        let mut ride = m.ride.lock().await;
        if ride.seats.first() != Some(&self.entity_id()) {
            return;
        }
        // Release ends charging. An ongoing jump ends only on server-side landing.
        let Some(power) = charge else {
            ride.last_move = None;
            return;
        };
        if !(0..=100).contains(&power)
            || ride.jumping
            || !e.on_ground.load(Relaxed)
            || self.controls.load(Relaxed) & 16 == 0
        {
            return;
        }
        let strength = if power >= 90 {
            1.0
        } else {
            0.4 + 0.4 * f64::from(power) / 90.
        };
        let yaw = f64::from(e.yaw.load()).to_radians();
        let forward = if self.controls.load(Relaxed) & 1 != 0 {
            0.4 * strength
        } else {
            0.
        };
        ride.jumping = true;
        e.on_ground.store(false, Relaxed);
        e.set_velocity(Vector3::new(
            -yaw.sin() * forward,
            0.7 * strength,
            yaw.cos() * forward,
        ))
        .await;
    }
    pub async fn move_vehicle(self: &Arc<Self>, p: pumpkin_protocol::server::play::SVehicleMove) {
        let id = self.riding.load(Relaxed);
        if id < 0 || !self.has_client_loaded() {
            return;
        }
        let world = self.world().await;
        let Some(target) = world.get_entity_by_id(id).await else {
            self.dismount().await;
            return;
        };
        let Some(m) = target.mob() else {
            return;
        };
        let e = target.get_entity();
        let name = e.entity_type.resource_name;
        if !boat(name) && !(horse(name) && m.animal.lock().await.saddle) {
            return;
        }
        {
            let ride = m.ride.lock().await;
            if ride.seats.first() != Some(&self.entity_id()) || ride.jumping {
                return;
            }
        }
        if !p.yaw.is_finite()
            || !p.pitch.is_finite()
            || !(p.x.abs() < 3e7 && p.z.abs() < 3e7 && p.y.abs() < 2048.)
        {
            self.correct_vehicle(e).await;
            return;
        }
        let start = e.pos.load();
        let requested = Vector3::new(p.x, p.y, p.z);
        let ev = crate::plugin::emit(crate::plugin::gameplay::RidableMoveEvent {
            player: self.clone(),
            vehicle: id,
            from: start,
            to: requested,
            cancelled: false,
        })
        .await;
        let pos = ev.to;
        let mut ride = m.ride.lock().await;
        if self.riding.load(Relaxed) != id
            || ride.seats.first() != Some(&self.entity_id())
            || ride.jumping
        {
            return;
        }
        let now = self.tick_counter.load(Relaxed);
        if ride.last_move.is_none_or(|(tick, _)| tick != now) {
            ride.last_move = Some((now, start));
        }
        let base = ride.last_move.map_or(start, |v| v.1);
        if ev.cancelled
            || !(pos.x.abs() < 3e7 && pos.z.abs() < 3e7 && pos.y.abs() < 2048.)
            || (base.x - pos.x).hypot(base.z - pos.z) > 1.5
            || pos.y - base.y > 1.3
            || base.y - pos.y > 4.0
        {
            drop(ride);
            self.correct_vehicle(e).await;
            return;
        }
        let delta = pos.sub(&start);
        let steps = (delta.length() * 2.).ceil().clamp(1., 20.) as usize;
        for i in 1..=steps {
            let f = i as f64 / steps as f64;
            let at = BlockPos::floored(
                start.x + delta.x * f,
                start.y + delta.y * f + 0.55,
                start.z + delta.z * f,
            );
            if !world
                .get_block_state(&at)
                .await
                .is_ok_and(|s| s.collision_shapes.is_empty())
            {
                drop(ride);
                self.correct_vehicle(e).await;
                return;
            }
        }
        let ground = p.ground
            && world
                .get_block_state(&BlockPos::floored(pos.x, pos.y - 0.05, pos.z))
                .await
                .is_ok_and(|s| !s.collision_shapes.is_empty());
        e.on_ground.store(ground, Relaxed);
        e.teleport(pos, p.yaw, p.pitch.clamp(-90., 90.)).await;
        drop(ride);
        if requested != pos {
            self.correct_vehicle(e).await;
        }
    }

    pub(crate) async fn boost_steerable(&self, slot: usize, stack: &ItemStack) -> bool {
        let id = self.riding.load(Relaxed);
        if id < 0 || self.gamemode.load() == GameMode::Spectator {
            return false;
        }
        let world = self.world().await;
        let Some(target) = world.get_entity_by_id(id).await else {
            return false;
        };
        let Some(m) = target.mob() else {
            return false;
        };
        let e = target.get_entity();
        let kind = e.entity_type.resource_name;
        let wear_amount = match (kind, stack.item.registry_key) {
            ("pig", "carrot_on_a_stick") => 7u32,
            ("strider", "warped_fungus_on_a_stick") => 1u32,
            _ => return false,
        };
        {
            let a = m.animal.lock().await;
            if !a.saddle || m.living_entity.health.load() <= 0. {
                return false;
            }
            let mut r = m.ride.lock().await;
            if r.seats.first() != Some(&self.entity_id()) || r.boost_ticks > 0 {
                return false;
            }
            let total = 140 + (rand::random::<u32>() % 841);
            r.boost_ticks = total;
            r.boost_total = total;
            drop(r);
            drop(a);
            let boost_meta = if kind == "pig" { 18 } else { 17 };
            e.send_meta_data(&[Metadata::new(
                boost_meta,
                MetaDataType::Integer,
                pumpkin_protocol::codec::var_int::VarInt(total as i32),
            )])
            .await;
        }
        if self.gamemode.load() != GameMode::Creative {
            let mut broke = false;
            let sync = {
                let mut inv = self.inventory.lock().await;
                if let Ok(cell) = inv.get_slot(slot)
                    && let Some(cur_stack) = cell.as_mut()
                    && cur_stack == stack
                    && let Some(max) = super::survival::durability_limit(cur_stack)
                {
                    let cur = super::survival::get_item_damage(cur_stack);
                    let unbreaking = super::enchanting::level(cur_stack, "unbreaking");
                    let mut actual = wear_amount;
                    if unbreaking > 0 {
                        use rand::Rng;
                        let mut rng = rand::thread_rng();
                        actual = 0;
                        for _ in 0..wear_amount {
                            if rng.gen_ratio(1, u32::from(unbreaking) + 1) {
                                actual += 1;
                                if actual >= max.saturating_sub(cur) {
                                    break;
                                }
                            }
                        }
                    }
                    if actual > 0 {
                        let next = cur.saturating_add(actual);
                        if next >= max {
                            *cell = Some(ItemStack::new(1, Item::FISHING_ROD));
                            broke = true;
                        } else {
                            super::survival::set_item_damage(cur_stack, next);
                        }
                        let data = pumpkin_protocol::codec::slot::Slot::from(cell.as_ref());
                        inv.increment_state_id();
                        Some((inv.state_id as i32, data))
                    } else {
                        None
                    }
                } else {
                    None
                }
            };
            if let Some((state_id, data)) = sync {
                self.client
                    .enqueue_packet(&pumpkin_protocol::client::play::CSetContainerSlot::new(
                        0,
                        state_id,
                        slot as i16,
                        &data,
                    ))
                    .await;
            }
            if broke {
                world
                    .play_sound(
                        pumpkin_data::sound::Sound::EntityItemBreak,
                        pumpkin_data::sound::SoundCategory::Players,
                        &self.position(),
                    )
                    .await;
            }
        }
        true
    }
}
impl MobEntity {
    pub async fn end_ride(&self) {
        let e = &self.living_entity.entity;
        let w = e.world.read().await.clone();
        let n = e.entity_type.resource_name;
        // Lock `animal` before `ride` to preserve the global lock order (`animal -> ride`).
        let drop_saddle = steerable(n) && std::mem::take(&mut self.animal.lock().await.saddle);
        let mut r = self.ride.lock().await;
        for id in r.seats.drain(..) {
            if let Some(p) = w.get_player_by_id(id).await {
                let _ = p.riding.compare_exchange(e.entity_id, -1, Relaxed, Relaxed);
            }
        }
        self.has_riders.store(false, Relaxed);
        r.sync(e).await;
        let drops = w
            .gamerules
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .do_entity_drops;
        if drops
            && vehicle(n)
            && let Some(item) = Item::from_registry_key(n)
        {
            crate::block::drop_stack(&w, &e.block_pos.load(), ItemStack::new(1, item)).await;
        }
        if drops && drop_saddle {
            crate::block::drop_stack(&w, &e.block_pos.load(), ItemStack::new(1, Item::SADDLE))
                .await;
        }
        if let Some(menu) = r.storage.take() {
            let viewer_ids: Vec<(u64, Vec<i32>)> = {
                let mut views = w.open_containers.write().await;
                let mut closed = Vec::new();
                views.retain(|&cid, v| {
                    if Arc::ptr_eq(&v.contents(), &menu) {
                        closed.push((cid, v.all_player_ids()));
                        false
                    } else {
                        true
                    }
                });
                closed
            };
            drop(r);
            for (cid, ids) in viewer_ids {
                for pid in ids {
                    if let Some(player) = w.get_player_by_id(pid).await
                        && player
                            .open_container
                            .compare_exchange(Some(cid), None)
                            .is_ok()
                    {
                        player
                            .bundle_selection
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .take();
                        if let Some(cursor) = player.carried_item.lock().await.take() {
                            player.return_stack(cursor).await;
                            player.sync_cursor().await;
                        }
                        let window = player.inventory.lock().await.total_opened_containers;
                        player
                            .client
                            .enqueue_packet(&pumpkin_protocol::client::play::CCloseContainer::new(
                                window.into(),
                            ))
                            .await;
                    }
                }
            }
            let mut menu = menu.lock().await;
            for slot in menu.all_slots() {
                if let Some(s) = slot.take() {
                    w.devices.pending.spill(&w, e.block_pos.load(), s).await;
                }
            }
        }
    }
    /// Prime via damage without exploding inside an explosion damage callback.
    pub(crate) async fn prime_cart(&self, fuse: u32) {
        let mut ride = self.ride.lock().await;
        if self.living_entity.health.load() > 0. && (ride.tnt_fuse.is_none() || fuse == 0) {
            ride.tnt_fuse = Some(fuse);
        }
    }

    pub async fn ride_tick(&self, server: &Server) -> bool {
        let e = &self.living_entity.entity;
        let n = e.entity_type.resource_name;
        if !vehicle(n) && !horse(n) && !llama(n) && !steerable(n) {
            return false;
        }
        let w = e.world.read().await.clone();
        let mut a = self.animal.lock().await;
        let mut r = self.ride.lock().await;
        r.ticks = r.ticks.wrapping_add(1);
        let mut passengers = vec![];
        for id in r.seats.clone() {
            if let Some(p) = w.get_player_by_id(id).await
                && p.riding.load(Relaxed) == e.entity_id
                && p.living_entity.health.load() > 0.
            {
                passengers.push(p);
            } else {
                r.seats.retain(|x| *x != id);
                self.has_riders.store(!r.seats.is_empty(), Relaxed);
                r.sync(e).await;
            }
        }
        if horse(n) || llama(n) {
            if let Some(storage) = r.storage.clone() {
                let menu = storage.lock().await;
                let slots = menu.all_slots_ref();
                let saddle = !llama(n) && slots[0].is_some();
                let armor = slots[1].cloned();
                drop(slots);
                drop(menu);
                if a.saddle != saddle {
                    a.saddle = saddle;
                    horse_flags(e, &a).await;
                }
                if r.armor != armor {
                    r.armor = armor.clone();
                    self.living_entity
                        .send_equipment_changes(&[(
                            EquipmentSlot::Body,
                            armor.unwrap_or(ItemStack::new(0, Item::AIR)),
                        )])
                        .await;
                }
            }
            let Some(p) = passengers.first() else {
                return false;
            };
            if horse(n) && r.jumping {
                self.navigator.lock().await.move_body(e, 0.08, true).await;
                r.jumping = !e.on_ground.load(Relaxed);
                p.correct_vehicle(e).await;
            }
            if a.owner.is_none() && r.ticks % 60 == 0 {
                let ok = rand::random::<u8>() % 100 < a.temper;
                if ok {
                    a.owner = Some(p.gameprofile.id);
                    horse_flags(e, &a).await;
                } else {
                    a.temper = (a.temper + 10).min(100);
                    r.seats.clear();
                    self.has_riders.store(false, Relaxed);
                    r.sync(e).await;
                    p.riding.store(-1, Relaxed);
                }
                w.send_entity_status(
                    e,
                    if ok {
                        EntityStatus::TameOcelotSuccess
                    } else {
                        EntityStatus::TameOcelotFailed
                    },
                )
                .await;
            }
        } else if steerable(n) {
            let is_strider = n == "strider";
            let mut strider_on_lava = false;
            if is_strider {
                let p_now = e.pos.load();
                let feet_cell = BlockPos::floored(p_now.x, p_now.y, p_now.z);
                let below_cell = BlockPos::floored(p_now.x, p_now.y - 0.1, p_now.z);
                let feet_lava = loaded_block_state(&w, feet_cell)
                    .await
                    .and_then(get_block_id_by_state_id)
                    == Some(Block::LAVA.id);
                let below_lava = loaded_block_state(&w, below_cell)
                    .await
                    .and_then(get_block_id_by_state_id)
                    == Some(Block::LAVA.id);
                let in_lava = feet_lava || below_lava;
                strider_on_lava = in_lava;
                if in_lava {
                    let lava_y = if feet_lava {
                        f64::from(feet_cell.0.y) + 0.875
                    } else {
                        f64::from(below_cell.0.y) + 0.875
                    };
                    if p_now.y < lava_y {
                        e.on_ground.store(true, Relaxed);
                        e.teleport(
                            Vector3::new(p_now.x, lava_y, p_now.z),
                            e.yaw.load(),
                            e.pitch.load(),
                        )
                        .await;
                    }
                }
                if r.ticks % 20 == 0 {
                    e.send_meta_data(&[Metadata::new(18, MetaDataType::Boolean, !in_lava)])
                        .await;
                }
            }
            let Some(p) = passengers.first() else {
                if r.boost_ticks > 0 {
                    r.boost_ticks = 0;
                }
                // Keep unridden lava-floating striders from being pulled down by ground gravity.
                return strider_on_lava;
            };
            let stick_key = if is_strider {
                "warped_fungus_on_a_stick"
            } else {
                "carrot_on_a_stick"
            };
            let holding_stick = {
                let inv = p.inventory.lock().await;
                inv.held_item()
                    .is_some_and(|s| s.item.registry_key == stick_key)
                    || inv
                        .offhand_slot()
                        .is_some_and(|s| s.item.registry_key == stick_key)
            };
            if a.saddle && holding_stick {
                let yaw_deg = p.living_entity.entity.yaw.load();
                let yaw_rad = f64::from(yaw_deg).to_radians();
                let mut speed = if is_strider {
                    if strider_on_lava { 0.20 } else { 0.11 }
                } else {
                    0.11
                };
                if r.boost_ticks > 0 {
                    let elapsed = r.boost_total.saturating_sub(r.boost_ticks);
                    let progress = if r.boost_total > 0 {
                        f64::from(elapsed) / f64::from(r.boost_total)
                    } else {
                        1.0
                    };
                    speed *= 1.0 + 1.15 * (std::f64::consts::PI * progress).sin().max(0.0);
                    r.boost_ticks -= 1;
                }
                let pos = e.pos.load();
                let dx = -yaw_rad.sin() * speed;
                let dz = yaw_rad.cos() * speed;
                let nx = pos.x + dx;
                let nz = pos.z + dz;
                let target_cell = BlockPos::floored(nx, pos.y + 0.1, nz);
                let head_cell = BlockPos::floored(nx, pos.y + 1.1, nz);
                // Halt cleanly at unloaded chunk boundaries instead of falling through unloaded terrain.
                if let Some(target_id) = loaded_block_state(&w, target_cell).await {
                    let blocked = collision_shapes(target_id).is_some_and(|s| !s.is_empty());
                    let next_pos = if !blocked {
                        let below = BlockPos::floored(nx, pos.y - 0.15, nz);
                        loaded_block_state(&w, below).await.map(|below_state| {
                            let lava_floor = is_strider
                                && get_block_id_by_state_id(below_state) == Some(Block::LAVA.id);
                            let solid_floor = lava_floor
                                || collision_shapes(below_state).is_some_and(|s| !s.is_empty());
                            let ny = if solid_floor {
                                pos.y
                            } else {
                                (pos.y - 0.25).max(-64.0)
                            };
                            Vector3::new(nx, ny, nz)
                        })
                    } else {
                        // 1-block step-up if space above obstacle is clear.
                        let step_clear = loaded_block_state(&w, head_cell)
                            .await
                            .is_some_and(|id| collision_shapes(id).is_none_or(|s| s.is_empty()));
                        step_clear.then(|| Vector3::new(nx, pos.y.floor() + 1.0, nz))
                    };
                    if let Some(np) = next_pos {
                        e.teleport(np, yaw_deg, 0.0).await;
                    }
                }
            }
            drop(r);
            drop(a);
            let y_off = if is_strider { 1.3 } else { 0.6 };
            for p in passengers {
                let old = p.living_entity.entity.chunk_pos.load();
                p.living_entity
                    .entity
                    .set_pos(e.pos.load().add_raw(0., y_off, 0.));
                if p.living_entity.entity.chunk_pos.load() != old {
                    crate::world::chunker::update_position(&p).await;
                }
            }
            return true;
        } else if n.ends_with("minecart") {
            let before = r.tnt_fuse;
            let impact_speed = r.velocity.0.hypot(r.velocity.1);
            let mut fell_into_void = false;
            if before != Some(0) {
                fell_into_void = cart(e, &mut r, passengers.first()).await == CartOutcome::Void;
            }
            if fell_into_void {
                for id in r.seats.drain(..) {
                    if let Some(p) = w.get_player_by_id(id).await {
                        let _ = p.riding.compare_exchange(e.entity_id, -1, Relaxed, Relaxed);
                    }
                }
                self.has_riders.store(false, Relaxed);
                r.sync(e).await;
                let storage = r.storage.take();
                drop(r);
                drop(a);
                if let Some(menu) = storage {
                    let viewer_ids: Vec<(u64, Vec<i32>)> = {
                        let mut views = w.open_containers.write().await;
                        let mut closed = Vec::new();
                        views.retain(|&cid, v| {
                            if Arc::ptr_eq(&v.contents(), &menu) {
                                closed.push((cid, v.all_player_ids()));
                                false
                            } else {
                                true
                            }
                        });
                        closed
                    };
                    for (cid, ids) in viewer_ids {
                        for pid in ids {
                            if let Some(player) = w.get_player_by_id(pid).await
                                && player
                                    .open_container
                                    .compare_exchange(Some(cid), None)
                                    .is_ok()
                            {
                                player
                                    .bundle_selection
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .take();
                                if let Some(cursor) = player.carried_item.lock().await.take() {
                                    player.return_stack(cursor).await;
                                    player.sync_cursor().await;
                                }
                                let window = player.inventory.lock().await.total_opened_containers;
                                player
                                    .client
                                    .enqueue_packet(
                                        &pumpkin_protocol::client::play::CCloseContainer::new(
                                            window.into(),
                                        ),
                                    )
                                    .await;
                            }
                        }
                    }
                }
                if self.living_entity.health.swap(0.) > 0. {
                    e.remove().await;
                }
                return true;
            }
            if n == "tnt_minecart"
                && let Some(left) = r.tnt_fuse
            {
                let speed = impact_speed
                    .max(r.velocity.0.hypot(r.velocity.1))
                    .max(r.fall_impact)
                    .min(5.);
                let announce = !r.fuse_announced;
                r.fuse_announced = true;
                r.tnt_fuse = Some(left.saturating_sub(1));
                // Never hold ride or animal locks across removal, events or area damage.
                drop(r);
                drop(a);
                if left <= 1 {
                    if self.living_entity.health.swap(0.) > 0. {
                        let pos = e.pos.load();
                        e.remove().await;
                        let power = 4. + rand::random::<f32>() * 1.5 * speed as f32;
                        w.cart_explosion(server, e.entity_id, pos, power).await;
                    }
                } else if announce {
                    e.tracked(
                        &w,
                        &pumpkin_protocol::client::play::CEntityStatus::new(e.entity_id, 10),
                    )
                    .await;
                    w.play_sound(
                        pumpkin_data::sound::Sound::EntityTntPrimed,
                        pumpkin_data::sound::SoundCategory::Blocks,
                        &e.pos.load(),
                    )
                    .await;
                }
                return true;
            }
        } else if passengers.is_empty() {
            let at = e.block_pos.load();
            if w.get_block(&at).await.is_ok_and(|b| b.name == "water") {
                let p = e.pos.load();
                let y = at.0.y as f64 + 0.9;
                if (p.y - y).abs() > 0.01 {
                    e.teleport(Vector3::new(p.x, y, p.z), e.yaw.load(), 0.)
                        .await;
                }
            } else {
                self.navigator.lock().await.move_body(e, 0.04, false).await;
            }
        }
        drop(r);
        drop(a);
        for p in passengers {
            let old = p.living_entity.entity.chunk_pos.load();
            p.living_entity.entity.set_pos(e.pos.load().add_raw(
                0.,
                if horse(n) {
                    1.2
                } else if llama(n) {
                    1.25
                } else {
                    0.35
                },
                0.,
            ));
            if p.living_entity.entity.chunk_pos.load() != old {
                crate::world::chunker::update_position(&p).await;
            }
        }
        true
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum CartOutcome {
    Normal,
    Void,
}

const CART_HALF_WIDTH: f64 = 0.49;
const CART_HEIGHT: f64 = 0.70;
const CART_GRAVITY: f64 = 0.04;
const CART_WATER_GRAVITY: f64 = 0.02;
const CART_VOID_Y: f64 = -128.0;

#[inline]
const fn is_rail_block_id(id: u16) -> bool {
    id == Block::RAIL.id
        || id == Block::POWERED_RAIL.id
        || id == Block::DETECTOR_RAIL.id
        || id == Block::ACTIVATOR_RAIL.id
}

#[inline]
fn block_state_in_chunk(
    chunk: &pumpkin_world::chunk::ChunkData,
    rel_x: i32,
    y: i32,
    rel_z: i32,
) -> u16 {
    if !(-64..320).contains(&y) {
        return 0;
    }
    chunk
        .blocks
        .get_block(ChunkRelativeBlockCoordinates::from(Vector3::new(
            rel_x, y, rel_z,
        )))
        .unwrap_or(0)
}

async fn loaded_block_state(world: &crate::world::World, pos: BlockPos) -> Option<u16> {
    let chunk = world
        .level
        .try_get_chunk(Vector2::new(pos.0.x >> 4, pos.0.z >> 4))
        .map(|c| c.value().clone())?;
    if !(-64..320).contains(&pos.0.y) {
        return Some(0);
    }
    let guard = chunk.read().await;
    Some(block_state_in_chunk(
        &guard,
        pos.0.x & 15,
        pos.0.y,
        pos.0.z & 15,
    ))
}

#[inline]
fn has_support_at_y(
    state_id: u16,
    block_x: i32,
    block_y: i32,
    block_z: i32,
    pos_x: f64,
    foot_y: f64,
    pos_z: f64,
) -> bool {
    if state_id == 0 {
        return false;
    }
    let Some(shapes) = collision_shapes(state_id) else {
        return false;
    };
    let min_top = foot_y - 0.05;
    let bx = block_x as f64;
    let by = block_y as f64;
    let bz = block_z as f64;
    shapes.iter().any(|s| {
        by + s.max[1] >= min_top
            && pos_x + CART_HALF_WIDTH > bx + s.min[0]
            && pos_x - CART_HALF_WIDTH < bx + s.max[0]
            && pos_z + CART_HALF_WIDTH > bz + s.min[2]
            && pos_z - CART_HALF_WIDTH < bz + s.max[2]
    })
}

/// Zero-allocation, single-chunk-fast-path collision visitor over loaded chunks.
/// Returns `false` if any overlapped chunk is unloaded (never loads chunks).
async fn visit_loaded_boxes(
    world: &crate::world::World,
    min_x: f64,
    max_x: f64,
    min_y: f64,
    max_y: f64,
    min_z: f64,
    max_z: f64,
    mut f: impl FnMut(f64, f64, f64, f64, f64, f64),
) -> bool {
    let bx0 = min_x.floor() as i32;
    let bx1 = max_x.floor() as i32;
    let bz0 = min_z.floor() as i32;
    let bz1 = max_z.floor() as i32;
    let by0 = (min_y.floor() as i32 - 1).max(-64);
    let by1 = (max_y.floor() as i32).min(319);
    let cx0 = bx0 >> 4;
    let cx1 = bx1 >> 4;
    let cz0 = bz0 >> 4;
    let cz1 = bz1 >> 4;

    if cx0 == cx1 && cz0 == cz1 {
        let Some(chunk) = world
            .level
            .try_get_chunk(Vector2::new(cx0, cz0))
            .map(|c| c.value().clone())
        else {
            return false;
        };
        if by0 <= by1 {
            let guard = chunk.read().await;
            for x in bx0..=bx1 {
                let rx = x & 15;
                for z in bz0..=bz1 {
                    let rz = z & 15;
                    for y in by0..=by1 {
                        let state = block_state_in_chunk(&guard, rx, y, rz);
                        if state == 0 {
                            continue;
                        }
                        if let Some(shapes) = collision_shapes(state) {
                            let xf = x as f64;
                            let yf = y as f64;
                            let zf = z as f64;
                            for s in shapes.iter() {
                                f(
                                    xf + s.min[0],
                                    xf + s.max[0],
                                    yf + s.min[1],
                                    yf + s.max[1],
                                    zf + s.min[2],
                                    zf + s.max[2],
                                );
                            }
                        }
                    }
                }
            }
        }
        return true;
    }

    for cx in cx0..=cx1 {
        for cz in cz0..=cz1 {
            let Some(chunk) = world
                .level
                .try_get_chunk(Vector2::new(cx, cz))
                .map(|c| c.value().clone())
            else {
                return false;
            };
            if by0 <= by1 {
                let guard = chunk.read().await;
                let x0 = bx0.max(cx * 16);
                let x1 = bx1.min(cx * 16 + 15);
                let z0 = bz0.max(cz * 16);
                let z1 = bz1.min(cz * 16 + 15);
                for x in x0..=x1 {
                    let rx = x & 15;
                    for z in z0..=z1 {
                        let rz = z & 15;
                        for y in by0..=by1 {
                            let state = block_state_in_chunk(&guard, rx, y, rz);
                            if state == 0 {
                                continue;
                            }
                            if let Some(shapes) = collision_shapes(state) {
                                let xf = x as f64;
                                let yf = y as f64;
                                let zf = z as f64;
                                for s in shapes.iter() {
                                    f(
                                        xf + s.min[0],
                                        xf + s.max[0],
                                        yf + s.min[1],
                                        yf + s.max[1],
                                        zf + s.min[2],
                                        zf + s.max[2],
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    true
}

async fn off_rail_cart(
    world: &crate::world::World,
    e: &Entity,
    r: &mut Ride,
    p: Option<&Arc<Player>>,
    pos: Vector3<f64>,
    in_water: bool,
    knock: Vector3<f64>,
) -> CartOutcome {
    let (mut vx, mut vz) = r.velocity;
    let mut vy = r.vy;
    vx += knock.x;
    vy += knock.y;
    vz += knock.z;
    if let Some(player) = p
        && player.controls.load(Relaxed) & 1 != 0
        && vx.hypot(vz) < 0.1
    {
        let yaw = f64::from(player.living_entity.entity.yaw.load()).to_radians();
        vx -= yaw.sin() * 0.05;
        vz += yaw.cos() * 0.05;
    }
    if r.fuel > 0 {
        r.fuel -= 1;
    }
    let horiz_speed = vx.hypot(vz);
    if horiz_speed > 0.4 {
        let scale = 0.4 / horiz_speed;
        vx *= scale;
        vz *= scale;
    }

    if in_water {
        r.fall_distance = 0.0;
        vy = (vy - CART_WATER_GRAVITY) * 0.8;
    } else {
        vy = (vy - CART_GRAVITY) * 0.98;
    }
    vy = vy.clamp(-3.92, 3.92);

    // 1. Resolve Y axis first (prevents tunneling through slabs/floors at high fall speed).
    let mut next_y = pos.y + vy;
    let mut hit_ground = false;
    let mut hit_ceiling = false;
    let y_min = pos.y.min(next_y);
    let y_max = pos.y.max(next_y) + CART_HEIGHT;
    let loaded = visit_loaded_boxes(
        world,
        pos.x - CART_HALF_WIDTH,
        pos.x + CART_HALF_WIDTH,
        y_min,
        y_max,
        pos.z - CART_HALF_WIDTH,
        pos.z + CART_HALF_WIDTH,
        |bmin_x, bmax_x, bmin_y, bmax_y, bmin_z, bmax_z| {
            if pos.x + CART_HALF_WIDTH <= bmin_x
                || pos.x - CART_HALF_WIDTH >= bmax_x
                || pos.z + CART_HALF_WIDTH <= bmin_z
                || pos.z - CART_HALF_WIDTH >= bmax_z
            {
                return;
            }
            if vy < 0.0 {
                if bmax_y <= pos.y + 1e-6 && bmax_y > next_y {
                    next_y = bmax_y;
                    hit_ground = true;
                }
            } else if vy > 0.0
                && bmin_y >= pos.y + CART_HEIGHT - 1e-6
                && bmin_y - CART_HEIGHT < next_y
            {
                next_y = bmin_y - CART_HEIGHT;
                hit_ceiling = true;
            }
        },
    )
    .await;
    if !loaded {
        r.velocity = (0.0, 0.0);
        r.vy = 0.0;
        return CartOutcome::Normal;
    }

    if hit_ground {
        let fell = (pos.y - next_y).max(0.0) as f32;
        let landed_in_water = in_water
            || loaded_block_state(world, BlockPos::floored(pos.x, next_y + 0.2, pos.z))
                .await
                .and_then(get_block_id_by_state_id)
                == Some(Block::WATER.id);
        if !landed_in_water {
            r.fall_distance += fell;
            if e.entity_type == EntityType::TNT_MINECART && r.fall_distance >= 3.0 {
                r.fall_impact = (f64::from(r.fall_distance) / 10.0).min(5.0);
                r.tnt_fuse = Some(0);
            }
        }
        r.fall_distance = 0.0;
        vy = 0.0;
        e.on_ground.store(true, Relaxed);
    } else {
        if hit_ceiling {
            vy = 0.0;
        }
        e.on_ground.store(false, Relaxed);
        if in_water {
            r.fall_distance = 0.0;
        } else if next_y < pos.y {
            r.fall_distance += (pos.y - next_y) as f32;
        } else if next_y > pos.y {
            r.fall_distance = 0.0;
        }
    }

    // 2. Resolve X and Z axes only when horizontally moving.
    let mut next_x = pos.x;
    let mut next_z = pos.z;
    let mut hit_wall = false;
    let pre_impact_speed = vx.hypot(vz);

    if vx != 0.0 {
        let mut target_x = pos.x + vx;
        let x_min = pos.x.min(target_x) - CART_HALF_WIDTH;
        let x_max = pos.x.max(target_x) + CART_HALF_WIDTH;
        let ok = visit_loaded_boxes(
            world,
            x_min,
            x_max,
            next_y + 1e-4,
            next_y + CART_HEIGHT,
            pos.z - CART_HALF_WIDTH,
            pos.z + CART_HALF_WIDTH,
            |bmin_x, bmax_x, bmin_y, bmax_y, bmin_z, bmax_z| {
                if next_y + CART_HEIGHT <= bmin_y
                    || next_y + 1e-4 >= bmax_y
                    || pos.z + CART_HALF_WIDTH <= bmin_z
                    || pos.z - CART_HALF_WIDTH >= bmax_z
                {
                    return;
                }
                if vx > 0.0 {
                    if bmin_x >= pos.x + CART_HALF_WIDTH - 1e-6
                        && bmin_x - CART_HALF_WIDTH < target_x
                    {
                        target_x = bmin_x - CART_HALF_WIDTH;
                        hit_wall = true;
                    }
                } else if bmax_x <= pos.x - CART_HALF_WIDTH + 1e-6
                    && bmax_x + CART_HALF_WIDTH > target_x
                {
                    target_x = bmax_x + CART_HALF_WIDTH;
                    hit_wall = true;
                }
            },
        )
        .await;
        if !ok {
            r.velocity = (0.0, 0.0);
            r.vy = 0.0;
            return CartOutcome::Normal;
        }
        next_x = target_x;
        if hit_wall {
            vx = 0.0;
        }
    }

    if vz != 0.0 {
        let mut target_z = pos.z + vz;
        let mut hit_z = false;
        let z_min = pos.z.min(target_z) - CART_HALF_WIDTH;
        let z_max = pos.z.max(target_z) + CART_HALF_WIDTH;
        let ok = visit_loaded_boxes(
            world,
            next_x - CART_HALF_WIDTH,
            next_x + CART_HALF_WIDTH,
            next_y + 1e-4,
            next_y + CART_HEIGHT,
            z_min,
            z_max,
            |bmin_x, bmax_x, bmin_y, bmax_y, bmin_z, bmax_z| {
                if next_y + CART_HEIGHT <= bmin_y
                    || next_y + 1e-4 >= bmax_y
                    || next_x + CART_HALF_WIDTH <= bmin_x
                    || next_x - CART_HALF_WIDTH >= bmax_x
                {
                    return;
                }
                if vz > 0.0 {
                    if bmin_z >= pos.z + CART_HALF_WIDTH - 1e-6
                        && bmin_z - CART_HALF_WIDTH < target_z
                    {
                        target_z = bmin_z - CART_HALF_WIDTH;
                        hit_z = true;
                    }
                } else if bmax_z <= pos.z - CART_HALF_WIDTH + 1e-6
                    && bmax_z + CART_HALF_WIDTH > target_z
                {
                    target_z = bmax_z + CART_HALF_WIDTH;
                    hit_z = true;
                }
            },
        )
        .await;
        if !ok {
            r.velocity = (0.0, 0.0);
            r.vy = 0.0;
            return CartOutcome::Normal;
        }
        next_z = target_z;
        if hit_z {
            vz = 0.0;
            hit_wall = true;
        }
    }

    if hit_wall && e.entity_type == EntityType::TNT_MINECART && pre_impact_speed >= 0.1 {
        r.tnt_fuse = Some(0);
        r.fall_impact = r.fall_impact.max(pre_impact_speed);
    }

    if next_y < CART_VOID_Y {
        return CartOutcome::Void;
    }

    let drag = if in_water {
        0.8
    } else if hit_ground {
        0.5
    } else {
        0.95
    };
    vx *= drag;
    vz *= drag;
    if vx.abs() < 1e-4 {
        vx = 0.0;
    }
    if vz.abs() < 1e-4 {
        vz = 0.0;
    }
    r.velocity = (vx, vz);
    r.vy = vy;

    let next = Vector3::new(next_x, next_y, next_z);
    if next != pos {
        let yaw = if vx != 0.0 || vz != 0.0 {
            (-vx).atan2(vz).to_degrees() as f32
        } else {
            e.yaw.load()
        };
        if pumpkin_config::advanced_config().minecart_improvements {
            let movement = next.sub(&pos);
            e.set_pos(next);
            e.set_rotation(yaw, 0.);
            e.tracked(
                world,
                &pumpkin_protocol::client::play::tracking::CMinecartSteps {
                    id: e.entity_id.into(),
                    count: 1.into(),
                    position: super::sync::coords(next),
                    motion: super::sync::coords(movement),
                    yaw: (yaw * 256. / 360.).floor().rem_euclid(256.) as u8,
                    pitch: 0,
                    weight: (movement.length() as f32).max(1e-4),
                },
            )
            .await;
        } else {
            e.sync_motion(next, Vector3::new(vx, vy, vz), yaw, 0.).await;
        }
    }
    CartOutcome::Normal
}

async fn cart(e: &Entity, r: &mut Ride, p: Option<&Arc<Player>>) -> CartOutcome {
    let world = e.world.read().await.clone();
    let pos = e.pos.load();
    let mut at = e.block_pos.load();
    let chunk_key = Vector2::new(at.0.x >> 4, at.0.z >> 4);
    let Some(chunk) = world
        .level
        .try_get_chunk(chunk_key)
        .map(|c| c.value().clone())
    else {
        r.velocity = (0., 0.);
        r.vy = 0.;
        return CartOutcome::Normal;
    };

    // Single chunk read lock: detect nearby rail, water and off-rail support in one pass.
    let rx = at.0.x & 15;
    let rz = at.0.z & 15;
    let below_y = (pos.y - 0.05).floor() as i32;
    let (rail_match, in_water, supported_below) = {
        let guard = chunk.read().await;
        let mut found = None;
        let candidates: &[BlockPos] = if r.vy < -0.05 {
            &[at]
        } else {
            &[at, at.down(), at.up()]
        };
        for &cpos in candidates {
            let sid = block_state_in_chunk(&guard, rx, cpos.0.y, rz);
            if sid != 0
                && get_block_id_by_state_id(sid).is_some_and(is_rail_block_id)
                && let (Some(b), Some(s)) = (get_block_by_state_id(sid), get_state_by_state_id(sid))
            {
                found = Some((cpos, b, s));
                break;
            }
        }
        let water_y = (pos.y + 0.2).floor() as i32;
        let water_sid = block_state_in_chunk(&guard, rx, water_y, rz);
        let in_water =
            water_sid != 0 && get_block_id_by_state_id(water_sid) == Some(Block::WATER.id);
        let below_sid = block_state_in_chunk(&guard, rx, below_y, rz);
        let supported = has_support_at_y(below_sid, at.0.x, below_y, at.0.z, pos.x, pos.y, pos.z);
        (found, in_water, supported)
    };

    let Some((rail_pos, b, s)) = rail_match else {
        let knock = e.velocity.swap(Vector3::new(0., 0., 0.));
        let rider_push = p.is_some_and(|pl| pl.controls.load(Relaxed) & 1 != 0);
        // Ultra-fast O(1) idle sleep for parked off-rail minecarts on solid ground.
        if e.on_ground.load(Relaxed)
            && supported_below
            && !in_water
            && r.velocity == (0.0, 0.0)
            && r.vy == 0.0
            && knock.x == 0.0
            && knock.y == 0.0
            && knock.z == 0.0
            && r.fuel == 0
            && !rider_push
        {
            return CartOutcome::Normal;
        }
        return off_rail_cart(&world, e, r, p, pos, in_water, knock).await;
    };

    at = rail_pos;
    if e.entity_type == EntityType::TNT_MINECART && r.fall_distance >= 3.0 {
        r.fall_impact = (f64::from(r.fall_distance) / 10.0).min(5.0);
        r.tnt_fuse = Some(0);
        r.fall_distance = 0.0;
        r.vy = 0.0;
        return CartOutcome::Normal;
    }
    r.fall_distance = 0.0;
    r.fall_impact = 0.0;
    r.vy = 0.0;
    e.on_ground.store(true, Relaxed);
    if e.entity_type == EntityType::TNT_MINECART
        && r.tnt_fuse.is_none()
        && b.name == "activator_rail"
        && (prop(&b, s.id, "powered") == "true"
            || crate::block::blocks::redstone::block_receives_redstone_power(&world, &at).await)
    {
        r.tnt_fuse = Some(80);
    }
    let shape = prop(&b, s.id, "shape");
    let (mut vx, mut vz) = r.velocity;
    let knock = e.velocity.swap(Vector3::new(0., 0., 0.));
    vx += knock.x;
    vz += knock.z;
    if let Some(player) = p
        && player.controls.load(Relaxed) & 1 != 0
        && vx.hypot(vz) < 0.1
    {
        let yaw = f64::from(player.living_entity.entity.yaw.load()).to_radians();
        vx -= yaw.sin() * 0.05;
        vz += yaw.cos() * 0.05;
    }
    let ((ax, az), (bx, bz)): ((f64, f64), (f64, f64)) = match shape {
        "east_west" | "ascending_east" | "ascending_west" => ((0., 0.5), (1., 0.5)),
        "south_east" => ((0.5, 1.), (1., 0.5)),
        "south_west" => ((0.5, 1.), (0., 0.5)),
        "north_east" => ((0.5, 0.), (1., 0.5)),
        "north_west" => ((0.5, 0.), (0., 0.5)),
        _ => ((0.5, 0.), (0.5, 1.)),
    };
    let len = (bx - ax).hypot(bz - az);
    let (dx, dz) = ((bx - ax) / len, (bz - az) / len);
    let slope = match shape {
        "ascending_east" | "ascending_south" => 1.,
        "ascending_west" | "ascending_north" => -1.,
        _ => 0.,
    };
    let mut speed = vx.hypot(vz) * if vx * dx + vz * dz < 0. { -1. } else { 1. } - slope * 0.008;
    if b.name == "powered_rail" {
        if prop(&b, s.id, "powered") == "true"
            || crate::block::blocks::redstone::block_receives_redstone_power(&world, &at).await
        {
            if speed.abs() > 0.001 {
                speed += speed.signum() * 0.06;
            } else {
                for dir in [-1., 1.] {
                    let block = BlockPos::floored(
                        at.0.x as f64 + 0.5 + dx * dir,
                        at.0.y as f64,
                        at.0.z as f64 + 0.5 + dz * dir,
                    );
                    if loaded_block_state(&world, block)
                        .await
                        .is_some_and(|sid| !collision_shapes(sid).unwrap_or_default().is_empty())
                    {
                        speed = -dir * 0.02;
                        break;
                    }
                }
            }
        } else {
            speed *= 0.5;
        }
    }
    if r.fuel > 0 {
        r.fuel -= 1;
        speed = speed.signum() * 0.2;
    }
    speed = speed.clamp(-0.4, 0.4);
    if speed.abs() < 0.001 {
        r.velocity = (0., 0.);
        return CartOutcome::Normal;
    }
    let origin = at.0.to_f64();
    let d = (pos.x - origin.x - ax) * dx + (pos.z - origin.z - az) * dz + speed;
    let next = origin.add_raw(
        ax + d * dx,
        0.0625 + if slope < 0. { 1. - d } else { slope * d },
        az + d * dz,
    );
    let ahead = loaded_block_state(&world, BlockPos::floored(next.x, next.y + 0.5, next.z)).await;
    // Missing terrain can stop a cart, but only a confirmed impact can ignite it.
    if !ahead.is_some_and(|sid| collision_shapes(sid).unwrap_or_default().is_empty()) {
        if ahead.is_some() && e.entity_type == EntityType::TNT_MINECART && speed.abs() >= 0.1 {
            r.tnt_fuse = Some(0);
            r.velocity = (speed * dx, speed * dz);
        } else {
            r.velocity = (0., 0.);
        }
        return CartOutcome::Normal;
    }
    speed *= if e.entity_type == EntityType::CHEST_MINECART {
        // Empty storage carts coast farther. Use the same 0..15 fill level as a comparator.
        let mut signal = 0.;
        if let Some(menu) = &r.storage {
            let menu = menu.lock().await;
            let slots = menu.all_slots_ref();
            let fill: f64 = slots
                .iter()
                .flatten()
                .map(|s| {
                    f64::from(s.item_count) / f64::from(s.item.components.max_stack_size.max(1))
                })
                .sum();
            if fill > 0. {
                signal = (1. + (14. * fill / slots.len() as f64).floor()).min(15.);
            }
        }
        0.98 + (15. - signal) * 0.001
    } else if p.is_some() {
        0.997
    } else {
        0.96
    };
    r.velocity = (speed * dx, speed * dz);
    let yaw = (-dx).atan2(dz).to_degrees() as f32;
    if pumpkin_config::advanced_config().minecart_improvements {
        let movement = next.sub(&pos);
        e.set_pos(next);
        e.set_rotation(yaw, 0.);
        e.tracked(
            &world,
            &pumpkin_protocol::client::play::tracking::CMinecartSteps {
                id: e.entity_id.into(),
                count: 1.into(),
                position: super::sync::coords(next),
                motion: super::sync::coords(movement),
                yaw: (yaw * 256. / 360.).floor().rem_euclid(256.) as u8,
                pitch: 0,
                weight: (movement.length() as f32).max(1e-4),
            },
        )
        .await;
    } else {
        e.teleport(next, yaw, 0.).await;
    }
    CartOutcome::Normal
}

pub(crate) async fn spawn_vehicle(
    w: &std::sync::Arc<crate::world::World>,
    kind: EntityType,
    pos: pumpkin_util::math::vector3::Vector3<f64>,
    yaw: f32,
) -> bool {
    let n = kind.resource_name;
    let v = mob::from_type(kind, pos, w).await;
    v.get_entity().set_rotation(yaw, 0.);
    if let Some(m) = v.mob() {
        m.living_entity.health.store(4.);
        if matches!(n, "hopper_minecart" | "chest_minecart") {
            m.ride.lock().await.menu(n, false);
        }
    }
    w.spawn_entity(v).await
}
