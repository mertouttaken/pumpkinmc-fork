use std::sync::{Arc, atomic::AtomicU32};

use async_trait::async_trait;
use pumpkin_data::{damage::DamageType, item::Item};
use pumpkin_protocol::{
    client::play::{CTakeItemEntity, MetaDataType, Metadata},
    codec::slot::Slot,
};
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::item::ItemStack;
use tokio::sync::Mutex;

use crate::server::Server;

use super::{Entity, EntityBase, living::LivingEntity, player::Player};

pub struct ItemEntity {
    entity: Entity,
    physics: tokio::sync::Mutex<super::ai::path::Navigator>,
    item: Item,
    patch: pumpkin_world::item::ComponentPatch,
    item_age: AtomicU32,
    health: std::sync::atomic::AtomicU8,
    // These cannot be atomic values because we mutate their state based on what they are; we run
    // into the ABA problem
    item_count: Mutex<u32>,
    pickup_delay: std::sync::atomic::AtomicU8,
}

impl ItemEntity {
    pub(crate) fn item_id(&self) -> u16 {
        self.item.id
    }

    /// Returns true if there is no surviving stack to knock back.
    pub(crate) async fn blast(&self, amount: f32) -> bool {
        self.hurt_stack(amount, DamageType::EXPLOSION).await
    }

    async fn hurt_stack(&self, amount: f32, kind: DamageType) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        let base = match kind {
            DamageType::EXPLOSION | DamageType::PLAYER_EXPLOSION => {
                self.item.id == Item::NETHER_STAR.id
            }
            DamageType::IN_FIRE
            | DamageType::ON_FIRE
            | DamageType::LAVA
            | DamageType::CAMPFIRE
            | DamageType::HOT_FLOOR => matches!(
                self.item.registry_key,
                "ancient_debris"
                    | "netherite_block"
                    | "netherite_ingot"
                    | "netherite_scrap"
                    | "netherite_sword"
                    | "netherite_shovel"
                    | "netherite_pickaxe"
                    | "netherite_axe"
                    | "netherite_hoe"
                    | "netherite_helmet"
                    | "netherite_chestplate"
                    | "netherite_leggings"
                    | "netherite_boots"
            ),
            _ => false,
        };
        if !amount.is_finite()
            || amount <= 0.
            || self.entity.is_invulnerable_to(&kind)
            || super::components::resists(&self.patch, base, kind)
        {
            return false;
        }
        {
            // Serialize destruction with merges, hoppers, players and mob pickup.
            let mut count = self.item_count.lock().await;
            if *count == 0 {
                return true;
            }
            let health = self
                .health
                .load(Relaxed)
                .saturating_sub(amount.ceil() as u8);
            self.health.store(health, Relaxed);
            if health > 0 {
                return false;
            }
            *count = 0;
        }
        self.entity.remove().await;
        true
    }

    pub(super) fn matches_sample(&self, s: &ItemStack) -> bool {
        self.item.id == s.item.id && self.patch == s.patch
    }
    pub(super) async fn take_for_mob(&self, limit: u8) -> Option<ItemStack> {
        if self.pickup_delay.load(std::sync::atomic::Ordering::Relaxed) != 0 {
            return None;
        }
        // Share the counter with player pickup, merges and hopper extraction.
        let (taken, empty) = {
            let mut count = self.item_count.lock().await;
            let n = (*count).min(u32::from(limit));
            if n == 0 {
                return None;
            }
            *count -= n;
            (n as u8, *count == 0)
        };
        if empty {
            self.entity.remove().await;
        } else {
            self.send_meta_packet().await;
        }
        Some(ItemStack {
            item: self.item.clone(),
            item_count: taken,
            patch: self.patch.clone(),
        })
    }
    pub(crate) async fn absorb(&self, other: &Self) -> bool {
        if self.item.id != other.item.id || self.patch != other.patch {
            return false;
        }
        {
            let mut count = self.item_count.lock().await;
            let mut incoming = other.item_count.lock().await;
            if *count == 0
                || *incoming == 0
                || count.saturating_add(*incoming) > u32::from(self.item.components.max_stack_size)
            {
                return false;
            }
            *count += *incoming;
            *incoming = 0;
            self.item_age.store(0, std::sync::atomic::Ordering::Relaxed);
        }
        self.send_meta_packet().await;
        true
    }

    pub async fn new(entity: Entity, item_id: u16, count: u32) -> Self {
        entity
            .set_velocity(Vector3::new(
                rand::random::<f64>() * 0.2 - 0.1,
                0.2,
                rand::random::<f64>() * 0.2 - 0.1,
            ))
            .await;
        entity.yaw.store(rand::random::<f32>() * 360.0);
        Self {
            entity,
            physics: Default::default(),
            patch: Default::default(),
            item: Item::from_id(item_id).expect("We passed a bad item id into ItemEntity"),
            item_age: AtomicU32::new(0),
            health: std::sync::atomic::AtomicU8::new(5),
            item_count: Mutex::new(count),
            pickup_delay: std::sync::atomic::AtomicU8::new(10), // Vanilla pickup delay is 10 ticks
        }
    }
    pub async fn from_stack(entity: Entity, stack: ItemStack) -> Self {
        let mut item = Self::new(entity, stack.item.id, u32::from(stack.item_count)).await;
        item.patch = stack.patch;
        item
    }

    pub(crate) async fn throw_stack(
        world: &Arc<crate::world::World>,
        from: Vector3<f64>,
        target: Vector3<f64>,
        stack: ItemStack,
    ) -> bool {
        if stack.item_count == 0 {
            return false;
        }
        let entity = world.create_entity(from, pumpkin_data::entity::EntityType::ITEM);
        let delta = target.sub(&from);
        let dist = delta.length().max(0.01);
        let speed = (dist * 0.12).clamp(0.15, 0.35);
        let velocity = Vector3::new(
            delta.x / dist * speed,
            (delta.y / dist * speed + 0.15).clamp(0.05, 0.35),
            delta.z / dist * speed,
        );
        let item = Arc::new(Self::from_stack(entity, stack).await);
        item.entity.set_velocity(velocity).await;
        if !world.spawn_entity(item.clone()).await {
            return false;
        }
        item.send_meta_packet().await;
        true
    }
    pub async fn send_meta_packet(&self) {
        let mut stack = ItemStack::new(
            (*self.item_count.lock().await).min(255) as u8,
            self.item.clone(),
        );
        stack.patch = self.patch.clone();
        let slot = Slot::from(&stack);
        self.entity
            .send_meta_data(&[Metadata::new(8, MetaDataType::ItemStack, &slot)])
            .await;
    }
}

#[async_trait]
impl EntityBase for ItemEntity {
    fn dropped_item(&self) -> Option<&Self> {
        Some(self)
    }
    async fn tick(&self, _server: &Server) {
        self.physics
            .lock()
            .await
            .move_body(&self.entity, 0.04, false)
            .await;
        let _ = self.pickup_delay.try_update(
            std::sync::atomic::Ordering::Relaxed,
            std::sync::atomic::Ordering::Relaxed,
            |d| (d > 0).then(|| d - 1),
        );

        let age = self
            .item_age
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // Stagger contact probes across loaded drops and never request a new chunk.
        if age.wrapping_add(self.entity.entity_id as u32) % 10 == 0 {
            let world = self.entity.world.read().await.clone();
            if let Some(block) = super::ai::path::loaded_state(&world, self.entity.block_pos.load())
                .await
                .and_then(pumpkin_data::block::Block::from_state_id)
            {
                let contact = match block.name {
                    "fire" | "soul_fire" => Some((1., DamageType::IN_FIRE)),
                    "lava" => Some((4., DamageType::LAVA)),
                    _ => None,
                };
                if let Some((amount, kind)) = contact
                    && self.hurt_stack(amount, kind).await
                {
                    return;
                }
            }
        }
        let hopper = &pumpkin_config::advanced_config().hopper;
        if hopper.enabled
            && hopper.pickup_interval_ticks != 0
            && age % u32::from(hopper.pickup_interval_ticks) == 0
        {
            let world = self.entity.world.read().await.clone();
            let pos = self.entity.block_pos.load();
            if world
                .level
                .try_get_chunk(pos.chunk_and_chunk_relative_position().0)
                .is_none()
            {
                return;
            }
            let mut cart_menu = None;
            if world
                .hopper_minecart_count
                .load(std::sync::atomic::Ordering::Relaxed)
                > 0
            {
                let my_pos = self.entity.pos.load();
                let carts: Vec<_> = {
                    let entities = world.entities.read().await;
                    entities
                        .hopper_minecarts()
                        .iter()
                        .filter_map(|uuid| entities.get(uuid))
                        .filter(|e| e.get_entity().pos.load().squared_distance_to_vec(my_pos) < 1.5)
                        .cloned()
                        .collect()
                };
                for cart in carts {
                    if let Some(m) = cart.mob()
                        && let Some(storage) = m.ride.lock().await.storage.clone()
                    {
                        cart_menu = Some((storage, Some(cart.clone()), None));
                        break;
                    }
                }
            }
            for p in [pos, pos.down()] {
                let menu = if cart_menu.is_some() {
                    cart_menu.take()
                } else {
                    if !super::ai::path::loaded_state(&world, p)
                        .await
                        .filter(|&id| id != 0)
                        .and_then(pumpkin_world::block::registry::get_block_id_by_state_id)
                        .is_some_and(|id| id == pumpkin_data::block::Block::HOPPER.id)
                    {
                        continue;
                    }
                    if crate::block::storage::HOPPER_READ
                        .scope(
                            true,
                            crate::block::blocks::redstone::block_receives_redstone_power(
                                &world, &p,
                            ),
                        )
                        .await
                    {
                        break;
                    }
                    world
                        .open_containers
                        .read()
                        .await
                        .by_pos_named(p, "hopper")
                        .map(|(id, v)| (v.contents(), None, Some(id)))
                };
                if let Some((storage, cart, view_id)) = menu {
                    let mut menu = storage.lock().await;
                    // Removal may have drained this menu while we waited. A
                    // remover locks the registry or ride before the menu.
                    // Never wait for that outer lock while holding the menu.
                    let is_cart = cart.is_some();
                    let players = if let Some(cart) = cart {
                        let Some(mob) = cart.mob() else {
                            break;
                        };
                        let Ok(ride) = mob.ride.try_lock() else {
                            break;
                        };
                        if !ride
                            .storage
                            .as_ref()
                            .is_some_and(|s| Arc::ptr_eq(s, &storage))
                        {
                            break;
                        }
                        Vec::new()
                    } else {
                        let Ok(views) = world.open_containers.try_read() else {
                            break;
                        };
                        let Some(view) = view_id.and_then(|id| views.get(&id)) else {
                            break;
                        };
                        if !view.is_location(p) || !Arc::ptr_eq(&view.contents(), &storage) {
                            break;
                        }
                        view.all_player_ids()
                    };
                    let mut count = self.item_count.lock().await;
                    let mut stack = ItemStack::new(1, self.item.clone());
                    stack.patch = self.patch.clone();
                    let before = *count;
                    for slot in menu.all_slots().iter_mut() {
                        if *count == 0 {
                            break;
                        }
                        if slot.as_ref().is_some_and(|s| s != &stack) {
                            continue;
                        }
                        let s = slot.get_or_insert_with(|| {
                            let mut s = stack.clone();
                            s.item_count = 0;
                            s
                        });
                        let n = (*count).min(u32::from(
                            s.item
                                .components
                                .max_stack_size
                                .saturating_sub(s.item_count),
                        ));
                        s.item_count += n as u8;
                        *count -= n;
                    }
                    let left = *count;
                    drop(count);
                    drop(menu);
                    if left < before {
                        if is_cart {
                            let viewers: Vec<_> = world
                                .players
                                .read()
                                .await
                                .values()
                                .filter_map(|p| Some((p.clone(), p.open_container.load()?)))
                                .collect();
                            if !viewers.is_empty() {
                                let matched: Vec<_> = {
                                    let all = world.open_containers.read().await;
                                    viewers
                                        .into_iter()
                                        .filter_map(|(player, id)| {
                                            let c = all.get(&id)?;
                                            Arc::ptr_eq(&c.contents(), &storage)
                                                .then_some((player, id))
                                        })
                                        .collect()
                                };
                                for (player, id) in matched {
                                    player.sync_shared_menu(&world, id, &storage).await;
                                }
                            }
                        } else if let Some(vid) = view_id {
                            world.update_comparators(&p).await;
                            for id in players {
                                if let Some(player) = world.get_player_by_id(id).await
                                    && player.open_container.load() == Some(vid)
                                {
                                    player.sync_shared_menu(&world, vid, &storage).await;
                                }
                            }
                        }
                        if left == 0 {
                            self.entity.remove().await;
                            return;
                        }
                        self.send_meta_packet().await;
                    }
                }
                break;
            }
        }
        if age
            >= pumpkin_config::advanced_config()
                .performance
                .item_despawn_rate
        {
            // A merge can reset the age while this tick waits on a hopper.
            // Retire the count under the same lock used by every pickup.
            let mut count = self.item_count.lock().await;
            if *count == 0 || self.item_age.load(std::sync::atomic::Ordering::Relaxed) <= age {
                return;
            }
            *count = 0;
            drop(count);
            self.entity.remove().await;
        }
    }
    async fn damage(&self, amount: f32, damage_type: DamageType) -> bool {
        if !matches!(
            damage_type,
            DamageType::EXPLOSION
                | DamageType::PLAYER_EXPLOSION
                | DamageType::IN_FIRE
                | DamageType::ON_FIRE
                | DamageType::LAVA
                | DamageType::CAMPFIRE
                | DamageType::HOT_FLOOR
        ) {
            return false;
        }
        let before = self.health.load(std::sync::atomic::Ordering::Relaxed);
        self.hurt_stack(amount, damage_type).await
            || self.health.load(std::sync::atomic::Ordering::Relaxed) < before
    }

    async fn on_player_collision(&self, player: Arc<Player>) {
        if player.gamemode.load() == pumpkin_util::GameMode::Spectator
            || player.living_entity.health.load() <= 0.0
        {
            return;
        }
        let can_pickup = self.pickup_delay.load(std::sync::atomic::Ordering::Relaxed) == 0;

        if can_pickup {
            let mut inv = player.inventory.lock().await;
            let mut total_pick_up = 0;
            let mut slot_updates = Vec::new();
            let remove_entity = {
                let mut stack_size = self.item_count.lock().await;
                let max_stack = self.item.components.max_stack_size.max(1);
                while *stack_size > 0 {
                    if let Some(slot) = inv
                        .get_slot_filtered(&|s| {
                            s.is_some_and(|s| {
                                s.item.id == self.item.id
                                    && s.patch == self.patch
                                    && s.item_count < max_stack
                            })
                        })
                        .or_else(|| {
                            inv.get_empty_slot()
                                .filter(|i| *i != pumpkin_inventory::player::SLOT_OFFHAND)
                        })
                    {
                        // Fill the inventory while there are items in the stack and space in the inventory
                        let maybe_stack = inv
                            .get_slot(slot)
                            .expect("collect item slot returned an invalid slot");

                        if let Some(existing_stack) = maybe_stack {
                            // We have the item in this stack already

                            // This is bounded to `u8::MAX`
                            let amount_to_fill = u32::from(max_stack - existing_stack.item_count);
                            // This is also bounded to `u8::MAX` since `amount_to_fill` is max `u8::MAX`
                            let amount_to_add = amount_to_fill.min(*stack_size);
                            // Therefore this is safe

                            // Update referenced stack so next call to `get_pickup_item_slot` is
                            // correct
                            existing_stack.item_count += amount_to_add as u8;
                            total_pick_up += amount_to_add;

                            debug_assert!(amount_to_add > 0);
                            *stack_size -= amount_to_add;

                            slot_updates.push((slot, existing_stack.clone()));
                        } else {
                            // A new stack

                            // This is bounded to `u8::MAX`
                            let amount_to_fill = u32::from(max_stack);
                            // This is also bounded to `u8::MAX` since `amount_to_fill` is max `u8::MAX`
                            let amount_to_add = amount_to_fill.min(*stack_size);
                            total_pick_up += amount_to_add;

                            debug_assert!(amount_to_add > 0);
                            *stack_size -= amount_to_add;

                            // Therefore this is safe
                            let mut item_stack =
                                ItemStack::new(amount_to_add as u8, self.item.clone());
                            item_stack.patch = self.patch.clone();

                            // Update referenced stack so next call to `get_pickup_item_slot` is
                            // correct
                            *maybe_stack = Some(item_stack.clone());

                            slot_updates.push((slot, item_stack));
                        }
                    } else {
                        // We can't pick anything else up
                        break;
                    }
                }

                *stack_size == 0
            };

            if total_pick_up > 0 {
                player
                    .increment_stat(
                        crate::net::progression::STAT_PICKED_UP,
                        i32::from(self.item.id),
                        total_pick_up as i32,
                    )
                    .await;
                player
                    .client
                    .enqueue_packet(&CTakeItemEntity::new(
                        self.entity.entity_id.into(),
                        player.entity_id().into(),
                        total_pick_up.into(),
                    ))
                    .await;
            }

            // TODO: Can we batch slot updates?
            for (slot, stack) in slot_updates {
                player.update_single_slot(&mut inv, slot, stack).await;
            }

            if remove_entity {
                self.entity.remove().await;
            } else {
                // Update entity
                self.send_meta_packet().await;
            }
        }
    }

    fn get_entity(&self) -> &Entity {
        &self.entity
    }

    fn get_living_entity(&self) -> Option<&LivingEntity> {
        None
    }
}
