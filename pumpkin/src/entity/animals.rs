use super::{
    ai::path::NavigatorGoal,
    mob::{self, MobEntity},
    player::Player,
};
use pumpkin_data::{entity::EntityStatus, item::Item, sound::Sound};
use pumpkin_protocol::client::play::{EquipmentSlot, MetaDataType, Metadata};
use pumpkin_util::GameMode;
use pumpkin_world::item::ItemStack;

use std::sync::atomic::Ordering::Relaxed;

#[derive(Default)]
pub struct Animal {
    pub owner: Option<uuid::Uuid>,
    pub sit: bool,
    pub sheared: u32,
    pub age: i32,
    pub rotation: i32,
    pub love: u32,
    pub gear: [Option<ItemStack>; 6],
    pub last: Option<(i32, i32)>,
    pub saddle: bool,
    pub chest: bool,
    pub temper: u8,
}
pub fn horse(name: &str) -> bool {
    matches!(
        name,
        "horse" | "donkey" | "mule" | "skeleton_horse" | "zombie_horse"
    )
}
pub fn animal_kind(n: &str) -> bool {
    horse(n)
        || matches!(
            n,
            "sheep"
                | "cow"
                | "mooshroom"
                | "goat"
                | "pig"
                | "chicken"
                | "parrot"
                | "rabbit"
                | "wolf"
                | "cat"
                | "ocelot"
                | "fox"
                | "llama"
                | "panda"
                | "camel"
                | "turtle"
                | "armadillo"
                | "bee"
                | "axolotl"
                | "frog"
                | "sniffer"
                | "strider"
                | "trader_llama"
                | "polar_bear"
        )
}
fn food(name: &str, key: &str) -> bool {
    match name {
        "cow" | "mooshroom" | "sheep" | "goat" => key == "wheat",
        "pig" => matches!(key, "carrot" | "potato" | "beetroot"),
        "chicken" | "parrot" => matches!(
            key,
            "wheat_seeds"
                | "beetroot_seeds"
                | "pumpkin_seeds"
                | "melon_seeds"
                | "torchflower_seeds"
        ),
        "rabbit" => matches!(key, "carrot" | "golden_carrot" | "dandelion"),
        "wolf" => matches!(
            key,
            "chicken"
                | "beef"
                | "mutton"
                | "rabbit"
                | "porkchop"
                | "cooked_beef"
                | "cooked_chicken"
                | "cooked_porkchop"
                | "cooked_rabbit"
                | "cooked_mutton"
                | "rotten_flesh"
        ),
        "cat" | "ocelot" => matches!(key, "cod" | "salmon"),
        "horse" | "donkey" => matches!(
            key,
            "golden_apple" | "golden_carrot" | "enchanted_golden_apple"
        ),
        "fox" => matches!(key, "sweet_berries" | "glow_berries"),
        "llama" => key == "hay_block",
        "panda" => key == "bamboo",
        "camel" => key == "cactus",
        "turtle" => key == "seagrass",
        "armadillo" => key == "spider_eye",
        _ => false,
    }
}
impl Player {
    pub async fn interact_mob(
        &self,
        server: &crate::server::Server,
        id: i32,
        hand: i32,
        height: Option<f32>,
    ) {
        if self.gamemode.load() == GameMode::Spectator {
            return;
        }
        let world = self.world().await;
        let Some(target) = world.get_entity_by_id(id).await else {
            return;
        };
        let e = target.get_entity();
        if e.bounding_box.load().squared_magnitude(self.position()) > 25. {
            return;
        }
        let Some(m) = target.mob() else {
            return;
        };
        let mut animal = m.animal.lock().await;
        let tick = self.tick_counter.load(Relaxed);
        if animal
            .last
            .is_some_and(|(p, t)| p == self.entity_id() && tick.wrapping_sub(t) < 3)
        {
            return;
        }
        let held = self.hand_stack(hand).await;
        let key = held.as_ref().map_or("", |(_, s)| s.item.registry_key);
        let name = e.entity_type.resource_name;
        let owner = self.gameprofile.id;
        if hand == 0 && held.is_none() && self.hand_stack(1).await.is_some() {
            return;
        }
        animal.last = Some((self.entity_id(), tick));
        if frame(name) {
            if animal.gear[0].is_some() {
                animal.rotation = (animal.rotation + 1) % 8;
                e.send_meta_data(&[Metadata::new(
                    9,
                    MetaDataType::Integer,
                    pumpkin_protocol::codec::var_int::VarInt(animal.rotation),
                )])
                .await;
            } else if let Some((slot, s)) = held
                && self.consume_one(slot, &s, None).await
            {
                animal.gear[0] = Some(ItemStack { item_count: 1, ..s });
                frame_item(e, &animal).await;
            }
            return;
        }
        if name == "armor_stand" {
            let index =
                if key.ends_with("_helmet") || key.ends_with("_head") || key == "carved_pumpkin" {
                    5
                } else if key.ends_with("_chestplate") || key == "elytra" {
                    4
                } else if key.ends_with("_leggings") {
                    3
                } else if key.ends_with("_boots") {
                    2
                } else if held.is_some() {
                    0
                } else {
                    match height.unwrap_or(1.2) {
                        v if v > 1.6 => 5,
                        v if v > 0.9 => 4,
                        v if v > 0.4 => 3,
                        _ => 2,
                    }
                };
            let old = animal.gear[index].take();
            if let Some((slot, stack)) = held {
                if !self.consume_one(slot, &stack, None).await {
                    animal.gear[index] = old;
                    return;
                }
                animal.gear[index] = Some(ItemStack {
                    item_count: 1,
                    ..stack
                });
            }
            if let Some(old) = old {
                self.return_stack(old).await;
            }
            let kind = [
                EquipmentSlot::MainHand,
                EquipmentSlot::OffHand,
                EquipmentSlot::Feet,
                EquipmentSlot::Legs,
                EquipmentSlot::Chest,
                EquipmentSlot::Head,
            ];
            m.living_entity
                .send_equipment_changes(&[(
                    kind[index].clone(),
                    animal.gear[index]
                        .clone()
                        .unwrap_or(ItemStack::new(0, Item::AIR)),
                )])
                .await;
            return;
        }
        if let Some((slot, stack)) = held.as_ref() {
            if name == "sheep" && key == "shears" && animal.sheared == 0 && animal.age >= 0 {
                animal.sheared = 400;
                e.send_meta_data(&[Metadata::new(17, MetaDataType::Byte, 16i8)])
                    .await;
                e.play_sound(Sound::EntitySheepShear).await;
                let count = u32::from(rand::random::<u8>() % 3) + 1;
                self.drop_item(Item::WHITE_WOOL.id, count).await;
                self.wear(*slot, stack, 238).await;
                return;
            }
            let taming = match name {
                "wolf" => key == "bone",
                "cat" | "parrot" => food(name, key),
                _ => false,
            };
            if taming && animal.owner.is_none() {
                if !self.consume_one(*slot, stack, None).await {
                    return;
                }
                let success = rand::random::<u8>() % 3 == 0;
                if success {
                    animal.owner = Some(owner);
                    animal.sit = true;
                    e.send_meta_data(&[Metadata::new(17, MetaDataType::Byte, 5i8)])
                        .await;
                    e.send_meta_data(&[Metadata::new(
                        18,
                        MetaDataType::OptionalUuid,
                        Some(owner.as_u128().to_be_bytes()),
                    )])
                    .await;
                }
                world
                    .send_entity_status(
                        e,
                        if success {
                            EntityStatus::TameOcelotSuccess
                        } else {
                            EntityStatus::TameOcelotFailed
                        },
                    )
                    .await;
                return;
            }
            if food(name, key) && name != "parrot" {
                if (horse(name) || matches!(name, "wolf" | "cat")) && animal.owner.is_none() {
                    return;
                }
                if animal.age > 0 || animal.love > 0 {
                    return;
                }
                if !self.consume_one(*slot, stack, None).await {
                    return;
                }
                if animal.age < 0 {
                    animal.age = (animal.age + (-animal.age / 10).max(1)).min(0);
                    if animal.age == 0 {
                        e.send_meta_data(&[Metadata::new(16, MetaDataType::Boolean, false)])
                            .await;
                    }
                    return;
                }
                if name == "wolf" && m.living_entity.health.load() < 20. {
                    m.living_entity
                        .set_health((m.living_entity.health.load() + 4.).min(20.))
                        .await;
                    return;
                }
                animal.love = 600;
                world
                    .send_entity_status(e, EntityStatus::AddVillagerHeartParticles)
                    .await;
                return;
            }
        }
        if animal.owner == Some(owner) && matches!(name, "cat" | "wolf" | "parrot") {
            animal.sit = !animal.sit;
            e.send_meta_data(&[Metadata::new(
                17,
                MetaDataType::Byte,
                if animal.sit { 5i8 } else { 4i8 },
            )])
            .await;
            return;
        }
        if horse(name) || super::riding::vehicle(name) {
            self.mount_or_equip(server, m, &mut animal, held).await;
            return;
        }
        animal.last = None;
    }
}
impl MobEntity {
    pub async fn animal_tick(&self) {
        let e = &self.living_entity.entity;
        let world = e.world.read().await.clone();
        let mut a = self.animal.lock().await;
        if a.sheared > 0 {
            a.sheared -= 1;
            if a.sheared == 0 {
                if world
                    .get_block(&e.block_pos.load().down())
                    .await
                    .is_ok_and(|b| b.name == "grass_block")
                {
                    e.send_meta_data(&[Metadata::new(17, MetaDataType::Byte, 0i8)])
                        .await;
                } else {
                    a.sheared = 100;
                }
            }
        }
        if a.age != 0 {
            a.age -= a.age.signum();
            if a.age == 0 {
                e.send_meta_data(&[Metadata::new(16, MetaDataType::Boolean, false)])
                    .await;
            }
        }
        let pos = e.pos.load();
        let mut goal = None;
        if let Some(owner) = a.owner
            && !a.sit
            && !horse(e.entity_type.resource_name)
            && let Some(player) = world.players.read().await.get(&owner).cloned()
        {
            let target = player.position();
            if pos.squared_distance_to_vec(target) > 6.25 {
                goal = Some(target);
            }
        }
        if a.love > 0 {
            a.love -= 1;
            if a.love % 10 == 0 {
                let nearby: Vec<_> = world
                    .entities
                    .read()
                    .await
                    .values()
                    .filter(|x| {
                        x.get_entity().entity_id != e.entity_id
                            && x.get_entity().entity_type == e.entity_type
                            && x.get_entity().pos.load().squared_distance_to_vec(pos) < 64.
                    })
                    .cloned()
                    .collect();
                for other in nearby {
                    let Some(mate) = other.mob() else {
                        continue;
                    };
                    let Ok(mut b) = mate.animal.try_lock() else {
                        continue;
                    };
                    if b.love == 0 || mate.living_entity.health.load() <= 0. {
                        continue;
                    }
                    let target = other.get_entity().pos.load();
                    if pos.squared_distance_to_vec(target) > 6.25 {
                        goal = Some(target);
                        break;
                    }
                    a.love = 0;
                    b.love = 0;
                    a.age = 6000;
                    b.age = 6000;
                    let child = mob::from_type(e.entity_type, pos, &world).await;
                    if let Some(baby) = child.mob() {
                        let mut data = baby.animal.lock().await;
                        data.age = -24000;
                        data.owner = a.owner;
                    }
                    world.spawn_entity(child.clone()).await;
                    child
                        .get_entity()
                        .send_meta_data(&[Metadata::new(16, MetaDataType::Boolean, true)])
                        .await;
                    super::experience_orb::ExperienceOrbEntity::spawn(
                        &world,
                        pos,
                        1 + u32::from(rand::random::<u8>() % 7),
                    )
                    .await;
                    break;
                }
            }
        }
        if let Some(destination) = goal {
            self.navigator.lock().await.set_progress(NavigatorGoal {
                current_progress: pos,
                destination,
                speed: 0.18,
            });
        }
    }
}

pub fn frame(n: &str) -> bool {
    matches!(n, "item_frame" | "glow_item_frame")
}
async fn frame_item(e: &super::Entity, a: &Animal) {
    let slot = pumpkin_protocol::codec::slot::Slot::from(a.gear[0].as_ref());
    e.send_meta_data(&[Metadata::new(8, MetaDataType::ItemStack, slot)])
        .await;
}
impl Player {
    pub async fn hit_frame(&self, m: &MobEntity) {
        let e = &m.living_entity.entity;
        if !matches!(
            self.gamemode.load(),
            GameMode::Survival | GameMode::Creative
        ) || e.pos.load().squared_distance_to_vec(self.position()) > 25.
        {
            return;
        }
        let mut a = m.animal.lock().await;
        if m.living_entity.health.load() <= 0. {
            return;
        }
        let w = self.world().await;
        let creative = self.gamemode.load() == GameMode::Creative;
        if let Some(s) = a.gear[0].take() {
            a.rotation = 0;
            frame_item(e, &a).await;
            e.send_meta_data(&[Metadata::new(
                9,
                MetaDataType::Integer,
                pumpkin_protocol::codec::var_int::VarInt(0),
            )])
            .await;
            if !creative {
                crate::block::drop_stack(&w, &e.block_pos.load(), s).await;
            }
            return;
        }
        m.living_entity.health.store(0.);
        e.remove().await;
        if !creative && let Some(item) = Item::from_registry_key(e.entity_type.resource_name) {
            crate::block::drop_stack(&w, &e.block_pos.load(), ItemStack::new(1, item)).await;
        }
    }
    pub async fn place_frame(
        &self,
        loc: pumpkin_util::math::position::BlockPos,
        face: pumpkin_world::block::BlockDirection,
        slot: usize,
        s: &ItemStack,
    ) {
        if !matches!(
            self.gamemode.load(),
            GameMode::Survival | GameMode::Creative
        ) {
            return;
        }
        let w = self.world().await;
        let d = face.to_offset();
        let at = loc.offset(d);
        if !w
            .get_block_state(&loc)
            .await
            .is_ok_and(|s| !s.collision_shapes.is_empty())
            || !w.get_block_state(&at).await.is_ok_and(|s| s.replaceable)
        {
            return;
        }
        let pos =
            at.0.to_f64()
                .add_raw(0.5, 0.5, 0.5)
                .sub(&d.to_f64().multiply(0.46875, 0.46875, 0.46875));
        if w.entities.read().await.values().any(|t| {
            frame(t.get_entity().entity_type.resource_name)
                && t.get_entity().pos.load().squared_distance_to_vec(pos) < 0.01
        }) {
            return;
        }
        let Some(kind) = pumpkin_data::entity::EntityType::from_name(s.item.registry_key) else {
            return;
        };
        if !self.consume_one(slot, s, None).await {
            return;
        }
        let t = mob::from_type(kind, pos, &w).await;
        t.get_entity().spawn_data.store(face as i32, Relaxed);
        w.spawn_entity(t).await;
    }
}
