use super::{Entity, EntityBase, living::LivingEntity, player::Player};
use crate::server::Server;
use async_trait::async_trait;
use pumpkin_data::{
    damage::DamageType,
    entity::{EntityStatus, EntityType},
    item::Item,
    sound::Sound,
};
use pumpkin_inventory::player::{SLOT_CHEST, SLOT_OFFHAND};
use pumpkin_protocol::{
    client::play::{CSetContainerSlot, MetaDataType, Metadata},
    codec::{slot::Slot, var_int::VarInt},
};
use pumpkin_util::{GameMode, math::vector3::Vector3};
use pumpkin_world::item::ItemStack;
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering::Relaxed},
};

// Nutrition, saturation, always consumable, duration in ticks.
fn food(name: &str) -> Option<(u32, f32, bool, u8)> {
    Some(match name {
        "apple" => (4, 2.4, false, 32),
        "mushroom_stew" | "cooked_chicken" | "beetroot_soup" => (6, 7.2, false, 32),
        "bread" | "cooked_cod" | "baked_potato" | "cooked_rabbit" => (5, 6.0, false, 32),
        "porkchop" | "beef" | "rabbit" => (3, 1.8, false, 32),
        "cooked_porkchop" | "cooked_beef" => (8, 12.8, false, 32),
        "golden_apple" | "enchanted_golden_apple" => (4, 9.6, true, 32),
        "cod" | "salmon" | "cookie" | "sweet_berries" | "glow_berries" => (2, 0.4, false, 32),
        "tropical_fish" | "pufferfish" => (1, 0.2, false, 32),
        "cooked_salmon" | "cooked_mutton" => (6, 9.6, false, 32),
        "melon_slice" | "chicken" | "poisonous_potato" | "mutton" => (2, 1.2, false, 32),
        "dried_kelp" => (1, 0.6, false, 16),
        "rotten_flesh" => (4, 0.8, false, 32),
        "spider_eye" => (2, 3.2, false, 32),
        "carrot" => (3, 3.6, false, 32),
        "potato" => (1, 0.6, false, 32),
        "golden_carrot" => (6, 14.4, false, 32),
        "pumpkin_pie" => (8, 4.8, false, 32),
        "rabbit_stew" => (10, 12.0, false, 32),
        "chorus_fruit" => (4, 2.4, true, 32),
        "beetroot" => (1, 1.2, false, 32),
        "suspicious_stew" => (6, 7.2, true, 32),
        "honey_bottle" => (6, 1.2, true, 40),
        "potion" | "milk_bucket" => (0, 0.0, true, 32),
        _ => return None,
    })
}

pub struct Eating {
    slot: usize,
    stack: ItemStack,
    left: u8,
}

impl Player {
    pub async fn hand_stack(&self, hand: i32) -> Option<(usize, ItemStack)> {
        let mut inv = self.inventory.lock().await;
        let slot = match hand {
            0 => inv.get_selected_slot(),
            1 => SLOT_OFFHAND,
            _ => return None,
        };
        Some((slot, inv.get_slot(slot).ok()?.clone()?))
    }

    pub async fn return_stack(&self, stack: ItemStack) {
        let mut inv = self.inventory.lock().await;
        if let Some(slot) = inv.get_empty_slot_no_order() {
            self.update_single_slot(&mut inv, slot, stack).await;
        } else {
            drop(inv);
            self.drop_inventory_stack(stack).await;
        }
    }

    pub(crate) async fn consume_one(
        &self,
        slot: usize,
        stack: &ItemStack,
        remainder: Option<Item>,
    ) -> bool {
        let mut inv = self.inventory.lock().await;
        if slot != SLOT_OFFHAND && slot != inv.get_selected_slot() {
            return false;
        }
        let Ok(current) = inv.get_slot(slot) else {
            return false;
        };
        if current.as_ref() != Some(stack) {
            return false;
        }
        if self.gamemode.load() == GameMode::Creative {
            return true;
        }
        let mut leftover = remainder.map(|item| ItemStack::new(1, item));
        if let Some(held) = current {
            if held.item_count > 1 {
                held.item_count -= 1;
            } else {
                *current = leftover.take();
            }
        }
        let data = Slot::from(current.as_ref());
        inv.increment_state_id();
        self.client
            .enqueue_packet(&CSetContainerSlot::new(
                0,
                inv.state_id as i32,
                slot as i16,
                &data,
            ))
            .await;
        drop(inv);
        if let Some(other) = leftover {
            self.return_stack(other).await;
        }
        true
    }

    pub async fn start_eating(&self, slot: usize, stack: &ItemStack) -> bool {
        let Some((_, _, always, left)) = food(stack.item.registry_key) else {
            return false;
        };
        if !always
            && self.hunger_manager.level.load() >= 20
            && self.gamemode.load() != GameMode::Creative
        {
            return true;
        }
        let mut eating = self.eating.lock().await;
        if eating.is_none() {
            *eating = Some(Eating {
                slot,
                stack: stack.clone(),
                left,
            });
            drop(eating);
            self.hand_animation(if slot == SLOT_OFFHAND { 3 } else { 1 })
                .await;
        }
        true
    }

    pub(super) async fn hand_animation(&self, flags: i8) {
        self.living_entity
            .entity
            .send_meta_data(&[Metadata::new(8, MetaDataType::Byte, flags)])
            .await;
    }

    pub async fn stop_eating(&self) {
        if self.eating.lock().await.take().is_some() {
            self.hand_animation(0).await;
        }
    }

    pub async fn tick_use(&self) {
        let entity = &self.living_entity.entity;
        if entity.fall_flying.load(Relaxed) {
            if entity.on_ground.load(Relaxed) || !self.can_glide().await {
                entity.set_fall_flying(false).await;
            } else if self.tick_counter.load(Relaxed) % 20 == 0 {
                self.damage_item_slot(SLOT_CHEST, 1, false).await;
            }
        }
        let mut active = self.eating.lock().await;
        let Some(eat) = active.as_mut() else {
            return;
        };
        let hand = i32::from(eat.slot == SLOT_OFFHAND);
        if self.living_entity.health.load() <= 0.0
            || self
                .hand_stack(hand)
                .await
                .is_none_or(|(slot, item)| slot != eat.slot || item != eat.stack)
        {
            active.take();
            drop(active);
            self.hand_animation(0).await;
            return;
        }
        eat.left -= 1;
        if eat.left > 0 {
            return;
        }
        let eat = active.take().unwrap();
        drop(active);
        let name = eat.stack.item.registry_key;
        let (nutrition, saturation, _, _) = food(name).unwrap();
        let remainder = match name {
            "honey_bottle" | "potion" => Some(Item::GLASS_BOTTLE),
            "milk_bucket" => Some(Item::BUCKET),
            "beetroot_soup" | "suspicious_stew" | "rabbit_stew" | "mushroom_stew" => {
                Some(Item::BOWL)
            }
            _ => None,
        };
        if self.consume_one(eat.slot, &eat.stack, remainder).await {
            let h = &self.hunger_manager;
            let level = (h.level.load() + nutrition).min(20);
            h.level.store(level);
            h.saturation
                .store((h.saturation.load() + saturation).min(level as f32));
            if name == "golden_apple" || name == "enchanted_golden_apple" {
                self.apple(name == "enchanted_golden_apple").await;
            }
            if name == "milk_bucket" {
                self.clear_potion_effects().await;
            }
            if matches!(name, "potion" | "suspicious_stew") {
                self.apply_drink(&eat.stack).await;
            }
            self.send_health().await;
            self.world()
                .await
                .send_entity_status(entity, EntityStatus::ConsumeItem)
                .await;
        }
        self.hand_animation(0).await;
    }

    pub async fn can_glide(&self) -> bool {
        self.gamemode.load() != GameMode::Spectator
            && !self.abilities.lock().await.flying
            && self
                .inventory
                .lock()
                .await
                .get_slot(SLOT_CHEST)
                .is_ok_and(|slot| {
                    slot.as_ref().is_some_and(|stack| {
                        stack.item.id == Item::ELYTRA.id
                            && super::survival::get_item_damage(stack) < 431
                    })
                })
    }

    pub async fn launch_firework(&self, hand: i32, ground: Option<Vector3<f64>>) -> bool {
        let Some((slot, mut stack)) = self.hand_stack(hand).await else {
            return false;
        };
        if stack.item.id != Item::FIREWORK_ROCKET.id || self.gamemode.load() == GameMode::Spectator
        {
            return false;
        }
        let attached = ground.is_none();
        if attached && !self.living_entity.entity.fall_flying.load(Relaxed) {
            return false;
        }
        if !self.consume_one(slot, &stack, None).await {
            return false;
        }
        stack.item_count = 1;
        let duration = stack
            .patch
            .added
            .iter()
            .find(|(id, _)| *id == 56)
            .and_then(|(_, data)| data.first())
            .copied()
            .unwrap_or(1)
            .min(3);
        let world = self.world().await;
        let pos = ground.unwrap_or_else(|| self.position());
        let entity = world.create_entity(pos, EntityType::FIREWORK_ROCKET);
        let ttl = 10 * (1 + u32::from(duration))
            + u32::from(rand::random::<u8>() % 6 + rand::random::<u8>() % 7);
        let rocket = Arc::new(Rocket {
            entity,
            age: AtomicU32::new(0),
            ttl,
            owner: attached.then(|| self.entity_id()),
        });
        world.spawn_entity(rocket.clone()).await;
        rocket
            .entity
            .send_meta_data(&[Metadata::new(
                8,
                MetaDataType::ItemStack,
                Slot::from(&stack),
            )])
            .await;
        if attached {
            rocket
                .entity
                .send_meta_data(&[Metadata::new(
                    9,
                    MetaDataType::OptionalInt,
                    VarInt(self.entity_id() + 1),
                )])
                .await;
        }
        rocket
            .entity
            .play_sound(Sound::EntityFireworkRocketLaunch)
            .await;
        true
    }
}

struct Rocket {
    entity: Entity,
    age: AtomicU32,
    ttl: u32,
    owner: Option<i32>,
}
#[async_trait]
impl EntityBase for Rocket {
    fn get_entity(&self) -> &Entity {
        &self.entity
    }
    fn get_living_entity(&self) -> Option<&LivingEntity> {
        None
    }
    async fn damage(&self, _amount: f32, _kind: DamageType) -> bool {
        false
    }
    async fn tick(&self, _server: &Server) {
        let world = self.entity.world.read().await.clone();
        let age = self.age.fetch_add(1, Relaxed);
        if age >= self.ttl {
            world
                .send_entity_status(&self.entity, EntityStatus::ExplodeFireworkClient)
                .await;
            self.entity.remove().await;
        } else if let Some(owner) = self.owner {
            if let Some(player) = world.get_player_by_id(owner).await {
                self.entity.set_pos(player.position());
            } else {
                self.entity.remove().await;
            }
        } else {
            let pos = self
                .entity
                .pos
                .load()
                .add_raw(0., 0.05 * (1. + f64::from(age)), 0.);
            self.entity.set_pos(pos);
            self.entity.teleport(pos, 0., 0.).await;
        }
    }
}
