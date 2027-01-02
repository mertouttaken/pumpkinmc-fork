use super::{
    ai::path::NavigatorGoal,
    mob::{self, MobEntity},
    player::Player,
};
use pumpkin_data::{
    entity::{EntityStatus, EntityType},
    item::Item,
    sound::Sound,
};
use pumpkin_protocol::client::play::{EquipmentSlot, MetaDataType, Metadata};
use pumpkin_util::GameMode;
use pumpkin_world::item::ItemStack;

use std::sync::atomic::Ordering::Relaxed;

#[derive(Default)]
pub struct Animal {
    pub(crate) hunting_cooldown: i64,
    pub(crate) angry_at: Option<(i32, u16)>,
    pub(crate) nectar: bool,
    pub(crate) bee_data: Vec<u8>,
    pub(crate) hive: Option<pumpkin_util::math::position::BlockPos>,
    pub(crate) flower: Option<pumpkin_util::math::position::BlockPos>,
    pub(crate) pollen_ticks: u16,
    pub(crate) hive_cooldown: u16,
    pub(crate) stung_ticks: u16,
    pub(crate) crops_grown: u8,
    pub(crate) liked_noteblock: Option<(pumpkin_util::math::position::BlockPos, u16)>,
    pub(crate) ai_ticks: u32,
    pub(crate) panic: u8,
    pub(crate) roam: Option<(pumpkin_util::math::vector3::Vector3<f64>, u8)>,
    pub(crate) interest: Option<pumpkin_util::math::vector3::Vector3<f64>>,
    pub(crate) parent: Option<pumpkin_util::math::vector3::Vector3<f64>>,
    pub(crate) mate: Option<pumpkin_util::math::vector3::Vector3<f64>>,
    pub owner: Option<uuid::Uuid>,
    pub sit: bool,
    pub sheared: u32,
    pub age: i32,
    pub rotation: i32,
    pub love: u32,
    pub(crate) breeder: Option<uuid::Uuid>,
    pub gear: [Option<ItemStack>; 6],
    pub(crate) natural_wear: [u32; 4],
    pub(crate) natural_broken: u8,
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
pub fn llama(name: &str) -> bool {
    matches!(name, "llama" | "trader_llama")
}
pub fn steerable(name: &str) -> bool {
    matches!(name, "pig" | "strider")
}
pub fn llama_columns(e: &super::Entity) -> u8 {
    1 + (e.entity_uuid.as_bytes()[0] % 5)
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
        "llama" | "trader_llama" => key == "hay_block",
        "strider" => key == "warped_fungus",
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
        let held = self.hand_stack(hand).await;
        let key = held.as_ref().map_or("", |(_, s)| s.item.registry_key);
        if key == "name_tag"
            && let Some((slot, ref stack)) = held
            && let Some(m) = target.mob()
        {
            let kind = e.entity_type.resource_name;
            if e.entity_type.max_health.is_some()
                && !super::riding::vehicle(kind)
                && !frame(kind)
                && !matches!(kind, "end_crystal" | "ender_dragon")
                && let Some(new_name) = stack
                    .patch
                    .added
                    .iter()
                    .find(|(k, _)| *k == 5)
                    .and_then(|(_, b)| mob::spawn_data::item_name(b))
            {
                let mut animal = m.animal.lock().await;
                let tick = self.tick_counter.load(Relaxed);
                let debounced = animal
                    .last
                    .is_some_and(|(p, t)| p == self.entity_id() && tick.wrapping_sub(t) < 3);
                let already_same =
                    e.custom_name_clone().as_ref() == Some(&new_name) && e.persistent.load(Relaxed);
                let registered = world
                    .entities
                    .read()
                    .await
                    .get(&e.entity_uuid)
                    .is_some_and(|entry| entry.get_entity().entity_id == id);
                if !debounced
                    && !already_same
                    && registered
                    && m.living_entity.health.load() > 0.0
                    && self.consume_one(slot, stack, None).await
                {
                    let encoded = new_name.encode();
                    e.set_custom_name(new_name, true);
                    animal.last = Some((self.entity_id(), tick));
                    drop(animal);
                    e.send_custom_name(&encoded).await;
                }
                return;
            }
        }
        if e.entity_type == EntityType::VILLAGER
            && matches!(key, "bread" | "carrot" | "potato" | "beetroot")
            && let Some((slot, ref stack)) = held
            && let Some(m) = target.mob()
        {
            let mut animal = m.animal.lock().await;
            if m.living_entity.health.load() > 0.0
                && animal.age == 0
                && animal.love == 0
                && self.consume_one(slot, stack, None).await
            {
                animal.love = 600;
                animal.breeder = Some(self.gameprofile.id);
                drop(animal);
                world
                    .send_entity_status(e, EntityStatus::AddVillagerHeartParticles)
                    .await;
                // animal_tick pairs willing adults while holding both parents' locks.
                return;
            }
            drop(animal);
        }
        if e.entity_type == EntityType::ZOMBIE_VILLAGER
            && key == "golden_apple"
            && let Some((slot, ref stack)) = held
            && let Some(m) = target.mob()
            && m.living_entity.health.load() > 0.0
            && m.living_entity
                .get_effect(pumpkin_data::entity::EffectType::Weakness)
                .await
                .is_some()
        {
            let pos = e.pos.load();
            let cured = super::mob::from_type(EntityType::VILLAGER, pos, &world).await;
            let cured_uuid = cured.get_entity().entity_uuid;
            let biome = world.villager_origin(e).await;
            let _ = cured.get_entity().villager_origin.set(biome);
            let job = super::mob::villager::workstation(&world, e.block_pos.load()).await;
            if let Some(villager) = cured.mob() {
                villager
                    .from_spawner
                    .store(m.from_spawner.load(Relaxed), Relaxed);
                if let Some(name) = e.custom_name_clone() {
                    villager
                        .living_entity
                        .entity
                        .set_custom_name(name, e.persistent.load(Relaxed));
                } else if e.persistent.load(Relaxed) {
                    villager
                        .living_entity
                        .entity
                        .persistent
                        .store(true, Relaxed);
                }
            }
            // Commit payment and replacement together. No await while both locks are held.
            let mut inv = self.inventory.lock().await;
            if slot != pumpkin_inventory::player::SLOT_OFFHAND && slot != inv.get_selected_slot() {
                return;
            }
            let Ok(current) = inv.get_slot(slot) else {
                return;
            };
            let Some(held) = current.as_mut() else { return };
            if held != stack || held.item_count == 0 {
                return;
            }
            let creative = self.gamemode.load() == GameMode::Creative;
            {
                let mut trades = world.villager_trades.lock().await;
                let mut entities = world.entities.write().await;
                if m.living_entity.health.load() <= 0.
                    || !entities
                        .get(&e.entity_uuid)
                        .is_some_and(|entry| entry.get_entity().entity_id == id)
                    || entities.contains_key(&cured_uuid)
                    || e.chunk_pos.load() != cured.get_entity().chunk_pos.load()
                    || !crate::world::World::can_admit(&entities, cured.as_ref(), Some(id))
                    || !trades.register_cure(cured_uuid, self.gameprofile.id, biome, job)
                {
                    return;
                }
                if !creative {
                    held.item_count -= 1;
                    if held.item_count == 0 {
                        *current = None;
                    }
                }
                entities.remove(&e.entity_uuid);
                entities.insert(cured_uuid, cured.clone());
            }
            if !creative {
                inv.increment_state_id();
                self.sync_inventory_slot(&mut inv, slot).await;
            }
            drop(inv);
            e.release_leash(None).await;
            e.forget_all().await;
            world.publish_spawn(cured.as_ref()).await;
            self.grant_advancement("minecraft:story/cure_zombie_villager", "cured")
                .await;
            world
                .play_sound(
                    Sound::EntityZombieVillagerCure,
                    pumpkin_data::sound::SoundCategory::Neutral,
                    &pos,
                )
                .await;
            return;
        }
        if matches!(e.entity_type.resource_name, "villager" | "wandering_trader")
            && hand == 0
            && self.open_container.load().is_none()
        {
            if let Some(mob) = target.mob()
                && mob.living_entity.health.load() > 0.0
            {
                let tick = self.tick_counter.load(Relaxed);
                let a = mob.animal.lock().await;
                let debounced = a
                    .last
                    .is_some_and(|(p, t)| p == self.entity_id() && tick.wrapping_sub(t) < 3);
                let adult = a.age >= 0;
                drop(a);
                if adult && !debounced {
                    self.open_trader(server, id).await;
                }
            }
            return;
        }
        let Some(m) = target.mob() else {
            return;
        };
        let mut animal = m.animal.lock().await;
        if m.living_entity.health.load() <= 0.0 {
            return;
        }
        let tick = self.tick_counter.load(Relaxed);
        if animal
            .last
            .is_some_and(|(p, t)| p == self.entity_id() && tick.wrapping_sub(t) < 3)
        {
            return;
        }
        let name = e.entity_type.resource_name;
        let owner = self.gameprofile.id;
        if hand == 0 && held.is_none() && self.hand_stack(1).await.is_some() {
            return;
        }
        if name == "tadpole"
            && key == "slime_ball"
            && let Some((slot, ref stack)) = held
        {
            let remaining = mob::TADPOLE_TICKS - animal.age.clamp(0, mob::TADPOLE_TICKS);
            let registered = world
                .entities
                .read()
                .await
                .get(&e.entity_uuid)
                .is_some_and(|entry| entry.get_entity().entity_id == id);
            if remaining > 0
                && registered
                && m.living_entity.health.load() > 0.
                && self.consume_one(slot, stack, None).await
            {
                animal.last = Some((self.entity_id(), tick));
                animal.age = animal.age.max(0) + (remaining / 10).max(1);
                drop(animal);
                e.play_sound(Sound::EntityFrogEat).await;
            }
            return;
        }
        if mob::spawn_data::aquatic(name)
            && key == "water_bucket"
            && matches!(
                self.gamemode.load(),
                GameMode::Survival | GameMode::Creative
            )
            && let Some((slot, ref stack)) = held
        {
            animal.last = Some((self.entity_id(), tick));
            drop(animal);
            let mut inv = self.inventory.lock().await;
            if slot != pumpkin_inventory::player::SLOT_OFFHAND && slot != inv.get_selected_slot() {
                return;
            }
            let Ok(current) = inv.get_slot(slot) else {
                return;
            };
            let Some(in_hand) = current.as_mut() else {
                return;
            };
            if in_hand != stack || in_hand.item_count == 0 {
                return;
            }
            let mode = self.gamemode.load();
            if !matches!(mode, GameMode::Survival | GameMode::Creative)
                || e.bounding_box.load().squared_magnitude(self.position()) > 25.
            {
                return;
            }
            let creative = mode == GameMode::Creative;
            let filled;
            {
                let mut entities = world.entities.write().await;
                // Never wait for an animal lock while holding inventory or registry locks.
                let Ok(current_animal) = m.animal.try_lock() else {
                    return;
                };
                if m.living_entity.health.load() <= 0.
                    || !entities
                        .get(&e.entity_uuid)
                        .is_some_and(|entry| entry.get_entity().entity_id == id)
                {
                    return;
                }
                let Some(stack) = mob::spawn_data::bucket_stack(m, &current_animal) else {
                    return;
                };
                filled = stack;
                entities.remove(&e.entity_uuid);
            }
            let bucket_name = filled.item.registry_key;
            let mut overflow = None;
            if !creative {
                in_hand.item_count -= 1;
                if in_hand.item_count == 0 {
                    *current = Some(filled);
                } else {
                    overflow = Some(filled);
                }
                inv.increment_state_id();
                self.sync_inventory_slot(&mut inv, slot).await;
            } else {
                let already_has = (pumpkin_inventory::player::SLOT_INV_START
                    ..=pumpkin_inventory::player::SLOT_OFFHAND)
                    .any(|i| inv.get_slot(i).is_ok_and(|s| s.as_ref() == Some(&filled)));
                if !already_has {
                    overflow = Some(filled);
                }
            }
            drop(inv);
            self.advancement_event("filled_bucket", bucket_name).await;
            if let Some(extra) = overflow {
                self.return_stack(extra).await;
            }
            e.release_leash(None).await;
            e.forget_all().await;
            let sound = match name {
                "axolotl" => Sound::ItemBucketFillAxolotl,
                "tadpole" => Sound::ItemBucketFillTadpole,
                _ => Sound::ItemBucketFillFish,
            };
            let pos = e.pos.load();
            world
                .play_sound(sound, pumpkin_data::sound::SoundCategory::Neutral, &pos)
                .await;
            return;
        }
        if animal_kind(name)
            && (key == "lead"
                || e.leash
                    .lock()
                    .await
                    .is_some_and(|(holder, _)| holder == self.entity_id()))
        {
            animal.last = Some((self.entity_id(), tick));
            drop(animal);
            self.interact_leash(e, held).await;
            return;
        }
        animal.last = Some((self.entity_id(), tick));
        if name == "allay" {
            if m.living_entity.health.load() <= 0. {
                return;
            }
            if let Some((slot, s)) = held.as_ref() {
                if key == "amethyst_shard" && m.music_near(&world).await {
                    if m.special.beam.load(Relaxed) > 0 || !self.consume_one(*slot, s, None).await {
                        return;
                    }
                    let child = mob::from_type(EntityType::ALLAY, e.pos.load(), &world).await;
                    let dup_cooldown = pumpkin_config::advanced_config()
                        .entities
                        .allay_duplication_cooldown_ticks;
                    if let Some(other) = child.mob() {
                        other.special.beam.store(dup_cooldown, Relaxed);
                    }
                    if world.spawn_entity(child).await {
                        m.special.beam.store(dup_cooldown, Relaxed);
                    } else if self.gamemode.load() != GameMode::Creative {
                        self.return_stack(ItemStack {
                            item_count: 1,
                            ..s.clone()
                        })
                        .await;
                    }
                    return;
                }
                if animal.gear[0].is_some() || !self.consume_one(*slot, s, None).await {
                    return;
                }
                animal.owner = Some(owner);
                animal.gear[0] = Some(ItemStack {
                    item_count: 1,
                    ..s.clone()
                });
            } else if hand == 0 && animal.gear[0].is_some() {
                animal.owner = None;
                animal.liked_noteblock = None;
                for slot in [0, 1] {
                    if let Some(s) = animal.gear[slot].take() {
                        self.return_stack(s).await;
                    }
                }
            } else {
                return;
            }
            m.sync_sample(animal.gear[0].clone()).await;
            return;
        }
        if name == "painting" {
            return;
        }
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
            } else {
                return;
            }
            drop(animal);
            world.update_comparators(&e.block_pos.load()).await;
            return;
        }
        if name == "wolf"
            && animal.owner == Some(owner)
            && animal.age >= 0
            && m.living_entity.health.load() > 0.
            && let Some((slot, stack)) = held.as_ref()
            && matches!(key, "wolf_armor" | "armadillo_scute" | "shears")
        {
            use super::survival::{get_item_damage, set_item_damage};
            match key {
                "wolf_armor" if animal.gear[4].is_none() => {
                    if !self.consume_one(*slot, stack, None).await {
                        return;
                    }
                    animal.gear[4] = Some(ItemStack {
                        item_count: 1,
                        ..stack.clone()
                    });
                }
                "shears" if animal.gear[4].is_some() => {
                    if self.gamemode.load() != GameMode::Creative
                        && animal.gear[4]
                            .as_ref()
                            .is_some_and(|s| super::enchanting::level(s, "binding_curse") > 0)
                    {
                        return;
                    }
                    let armor = animal.gear[4].take().unwrap();
                    self.wear(*slot, stack).await;
                    self.return_stack(armor).await;
                }
                "armadillo_scute" if animal.sit => {
                    let Some(armor) = animal.gear[4].as_mut() else {
                        return;
                    };
                    let damage = get_item_damage(armor);
                    if damage == 0 || !self.consume_one(*slot, stack, None).await {
                        return;
                    }
                    set_item_damage(armor, damage.saturating_sub(8));
                    e.play_sound(Sound::ItemWolfArmorRepair).await;
                }
                _ => return,
            }
            m.sync_wolf_armor(&animal).await;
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
                e.send_meta_data(&[Metadata::new(17, MetaDataType::Byte, 16i8 | e.wool_color())])
                    .await;
                e.play_sound(Sound::EntitySheepShear).await;
                let count = u32::from(rand::random::<u8>() % 3) + 1;
                self.drop_item(e.wool().id, count).await;
                self.wear(*slot, stack).await;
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
                    self.advancement_event("tame_animal", name).await;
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
            if steerable(name)
                && key == "saddle"
                && !animal.saddle
                && animal.age >= 0
                && self.consume_one(*slot, stack, None).await
            {
                animal.saddle = true;
                let meta_index = if name == "pig" { 17 } else { 19 };
                e.send_meta_data(&[Metadata::new(meta_index, MetaDataType::Boolean, true)])
                    .await;
                e.play_sound(if name == "pig" {
                    Sound::EntityPigSaddle
                } else {
                    Sound::EntityStriderSaddle
                })
                .await;
                return;
            }
            if food(name, key) && name != "parrot" {
                if (horse(name) || llama(name) || matches!(name, "wolf" | "cat"))
                    && animal.owner.is_none()
                {
                    if llama(name) && self.consume_one(*slot, stack, None).await {
                        animal.temper = animal.temper.saturating_add(6).min(100);
                        m.living_entity.heal(10.).await;
                    }
                    return;
                }
                if animal.age > 0 || animal.love > 0 {
                    return;
                }
                if !self.consume_one(*slot, stack, None).await {
                    return;
                }
                if animal.age < 0 {
                    animal.age = (animal.age + (animal.age.saturating_neg() / 10).max(1)).min(0);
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
                animal.breeder = Some(self.gameprofile.id);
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
        if horse(name)
            || llama(name)
            || (steerable(name) && animal.saddle)
            || super::riding::vehicle(name)
        {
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
                    e.send_meta_data(&[Metadata::new(17, MetaDataType::Byte, e.wool_color())])
                        .await;
                } else {
                    a.sheared = 100;
                }
            }
        }
        if a.hunting_cooldown > 0 {
            a.hunting_cooldown -= 1;
        }
        if e.entity_type != EntityType::TADPOLE && a.age != 0 {
            a.age -= a.age.signum();
            if a.age == 0 {
                e.send_meta_data(&[Metadata::new(16, MetaDataType::Boolean, false)])
                    .await;
            }
        }
        if e.item_traits.get().is_some_and(|d| d.no_ai) {
            return;
        }
        let pos = e.pos.load();
        let name = e.entity_type.resource_name;
        let is_animal = animal_kind(name);
        if !is_animal
            && !matches!(
                name,
                "villager"
                    | "wandering_trader"
                    | "iron_golem"
                    | "snow_golem"
                    | "bat"
                    | "cod"
                    | "salmon"
                    | "squid"
                    | "glow_squid"
                    | "tropical_fish"
                    | "allay"
                    | "dolphin"
                    | "tadpole"
                    | "pufferfish"
                    | "enderman"
                    | "zombified_piglin"
                    | "piglin"
            )
            && super::ai::goal::target_goal::TargetGoal::range_for(name).is_none()
        {
            return;
        }
        a.ai_ticks = a.ai_ticks.wrapping_add(1);
        let mut goal = None;
        let mut speed = 0.18;
        if self.living_entity.time_until_regen.load(Relaxed) >= 19 && is_animal {
            a.panic = 80;
            a.love = 0;
            a.roam = None;
        }
        if let Some(owner) = a.owner
            && !a.sit
            && !horse(name)
            && let Some(player) = world.players.read().await.get(&owner).cloned()
        {
            let target = player.position();
            if pos.squared_distance_to_vec(target) > 6.25 {
                goal = Some(target);
            }
        }
        if a.love > 0 {
            a.love -= 1;
            goal = a.mate.or(goal);
            if a.love % 10 == 0 {
                a.mate = None;
                let nearby: Vec<_> = world
                    .entities
                    .read()
                    .await
                    .of_type(e.entity_type)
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
                        a.mate = Some(target);
                        goal = Some(target);
                        break;
                    }
                    a.love = 0;
                    b.love = 0;
                    a.age = pumpkin_config::advanced_config()
                        .performance
                        .breeding_delay_ticks;
                    b.age = a.age;
                    let child = mob::from_type(e.entity_type, pos, &world).await;
                    if let Some(baby) = child.mob() {
                        let mut data = baby.animal.lock().await;
                        data.age = -24000;
                        data.owner = a.owner;
                    }
                    if !world.spawn_entity(child.clone()).await {
                        return;
                    }
                    let breeder = a.breeder.take().or(b.breeder.take());
                    if let Some(id) = breeder
                        && let Some(player) = world.get_player_by_uuid(id).await
                    {
                        player.advancement_event("bred_animals", name).await;
                    }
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
        if a.love == 0 {
            a.mate = None;
        }
        if a.sit {
            self.navigator.lock().await.cancel();
            return;
        }
        if a.ai_ticks % 10 == 1 && (is_animal || name == "tadpole") {
            a.interest = None;
            let mut players: Vec<_> = world
                .nearby_player_list(pos, 10.)
                .await
                .into_iter()
                .filter(|p| {
                    p.gamemode.load() != GameMode::Spectator && p.living_entity.health.load() > 0.
                })
                .map(|p| (pos.squared_distance_to_vec(p.position()), p))
                .collect();
            players.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, player) in &players {
                for hand in [0, 1] {
                    if let Some((_, stack)) = player.hand_stack(hand).await {
                        let key = stack.item.registry_key;
                        if food(name, key)
                            || matches!(name, "tadpole" | "frog") && key == "slime_ball"
                            || name == "pig" && key == "carrot_on_a_stick"
                            || name == "strider"
                                && matches!(key, "warped_fungus" | "warped_fungus_on_a_stick")
                        {
                            a.interest = Some(player.position());
                            break;
                        }
                    }
                }
                if a.interest.is_some() {
                    break;
                }
            }
            if a.panic > 0
                && let Some((_, p)) = players.first()
            {
                let away = pos.sub(&p.position());
                let scale = 9. / away.length().max(0.1);
                a.roam = Some((pos.add(&away.multiply(scale, 0., scale)), 20));
            }
            if a.age < 0 {
                let entities = world.entities.read().await;
                a.parent = entities
                    .of_type(e.entity_type)
                    .filter_map(|t| {
                        let other = t.get_entity();
                        if other.entity_type != e.entity_type || other.entity_id == e.entity_id {
                            return None;
                        }
                        let p = other.pos.load();
                        let dist_sq = pos.squared_distance_to_vec(p);
                        if dist_sq > 256. {
                            return None;
                        }
                        let adult = t.mob()?;
                        (adult.living_entity.health.load() > 0.
                            && adult.animal.try_lock().ok()?.age >= 0)
                            .then_some((dist_sq, p))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, p)| p);
            }
        }
        if a.age < 0 && goal.is_none() {
            goal = a.parent.filter(|p| pos.squared_distance_to_vec(*p) > 9.);
        }
        if a.love == 0
            && let Some(p) = a.interest
        {
            goal = Some(p);
            speed = 0.21;
        }
        if a.panic > 0 {
            goal = None;
            a.panic -= 1;
        }
        if goal.is_none() {
            if a.roam.is_none() && (a.panic > 0 || rand::random::<u8>() < 3) {
                let angle = rand::random::<f64>() * std::f64::consts::TAU;
                let dy = if mob::walks(e.entity_type) {
                    0.
                } else {
                    rand::random::<f64>() * 4. - 2.
                };
                a.roam = Some((pos.add_raw(7. * angle.cos(), dy, 7. * angle.sin()), 75));
            }
            if let Some((p, t)) = a.roam {
                if t == 0 || pos.squared_distance_to_vec(p) < 1.21 {
                    a.roam = None;
                } else {
                    goal = Some(p);
                    a.roam = Some((p, t - 1));
                }
            }
            speed = if a.panic > 0 {
                0.31
            } else {
                match name {
                    "turtle" => 0.055,
                    "rabbit" | "wolf" | "cat" | "fox" => 0.16,
                    _ => 0.11,
                }
            };
        }
        if let Some(destination) = goal {
            if a.ai_ticks % 10 == 1 {
                e.look_at(destination).await;
            }
            if a.interest == Some(destination) && pos.squared_distance_to_vec(destination) < 6.25 {
                return;
            }
            self.navigator.lock().await.set_progress(NavigatorGoal {
                current_progress: pos,
                destination,
                speed,
            });
        }
    }
}

pub fn frame(n: &str) -> bool {
    matches!(n, "item_frame" | "glow_item_frame" | "painting")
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
        ) || e.bounding_box.load().squared_magnitude(self.position()) > 25.
        {
            return;
        }
        let mut a = m.animal.lock().await;
        if m.living_entity.health.load() <= 0. {
            return;
        }
        let w = self.world().await;
        let drops = self.gamemode.load() != GameMode::Creative
            && w.gamerules
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .do_entity_drops;
        if let Some(s) = a.gear[0].take() {
            a.rotation = 0;
            frame_item(e, &a).await;
            e.send_meta_data(&[Metadata::new(
                9,
                MetaDataType::Integer,
                pumpkin_protocol::codec::var_int::VarInt(0),
            )])
            .await;
            drop(a);
            w.update_comparators(&e.block_pos.load()).await;
            if drops {
                crate::block::drop_stack(&w, &e.block_pos.load(), s).await;
            }
            return;
        }
        m.living_entity.health.store(0.);
        e.remove().await;
        if drops && let Some(item) = Item::from_registry_key(e.entity_type.resource_name) {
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
        let Some(paid) = self.debit_one(slot, s, None).await else {
            return;
        };
        let t = mob::from_type(kind, pos, &w).await;
        t.get_entity().spawn_data.store(face as i32, Relaxed);
        if !w.spawn_entity(t).await && paid {
            self.refund_placement(slot, s).await;
        }
    }
}

use pumpkin_util::math::{position::BlockPos, vector3::Vector3};
use pumpkin_world::block::BlockDirection;
fn tiles(center: Vector3<f64>, face: BlockDirection, width: i32, height: i32) -> Vec<BlockPos> {
    let side = face.rotate_clockwise().opposite().to_offset();
    let mut cells = Vec::new();
    for i in 0..width {
        let offset = f64::from(2 * i + 1 - width) * 0.5;
        for j in 0..height {
            cells.push(BlockPos::floored(
                center.x + offset * f64::from(side.x),
                center.y + f64::from(2 * j + 1 - height) * 0.5,
                center.z + offset * f64::from(side.z),
            ));
        }
    }
    cells
}
pub(super) fn painting_bounds(e: &super::Entity, index: usize, face: BlockDirection) -> bool {
    let Some((_, v)) = pumpkin_registry::SYNCED_REGISTRIES
        .painting_variant
        .get_index(index)
    else {
        return false;
    };
    if !face.is_horizontal() {
        return false;
    }
    let pos = e.pos.load();
    let half = f64::from(v.width) / 2.;
    let (x, z) = if face.to_offset().x == 0 {
        (half, 1. / 32.)
    } else {
        (1. / 32., half)
    };
    e.bounding_box.store(
        pumpkin_util::math::boundingbox::BoundingBox::new(pos, pos).expand(
            x,
            f64::from(v.height) / 2.,
            z,
        ),
    );
    true
}
pub(super) async fn painting_supported(
    w: &Arc<crate::world::World>,
    m: &MobEntity,
    face: BlockDirection,
) -> bool {
    let index = m.animal.lock().await.rotation as usize;
    let Some((_, v)) = pumpkin_registry::SYNCED_REGISTRIES
        .painting_variant
        .get_index(index)
    else {
        return false;
    };
    for at in tiles(m.living_entity.entity.pos.load(), face, v.width, v.height) {
        if w.get_block_state(&at.offset(face.opposite().to_offset()))
            .await
            .is_ok_and(|s| s.collision_shapes.is_empty())
            || w.get_block_state(&at)
                .await
                .is_ok_and(|s| !s.collision_shapes.is_empty())
        {
            return false;
        }
    }
    true
}
use std::sync::Arc;
impl Player {
    pub async fn place_painting(
        &self,
        loc: BlockPos,
        face: BlockDirection,
        slot: usize,
        s: &ItemStack,
    ) {
        if !face.is_horizontal()
            || !matches!(
                self.gamemode.load(),
                GameMode::Survival | GameMode::Creative
            )
        {
            return;
        }
        let w = self.world().await;
        let d = face.to_offset();
        let at = loc.offset(d);
        let base =
            at.0.to_f64()
                .add_raw(0.5, 0.5, 0.5)
                .sub(&d.to_f64().multiply(0.46875, 0.46875, 0.46875));
        let side = face.rotate_clockwise().opposite().to_offset().to_f64();
        let variants = &pumpkin_registry::SYNCED_REGISTRIES.painting_variant;
        let allowed = pumpkin_data::tag::get_tag_values(
            pumpkin_data::tag::RegistryKey::PaintingVariant,
            "minecraft:placeable",
        )
        .unwrap_or_default();
        let nearby = w
            .entities
            .read()
            .await
            .values()
            .filter(|e| {
                frame(e.get_entity().entity_type.resource_name)
                    && e.get_entity().pos.load().squared_distance_to_vec(base) < 100.
                    && e.get_entity().spawn_data.load(Relaxed) == face as i32
            })
            .cloned()
            .collect::<Vec<_>>();
        let mut blocked = std::collections::HashSet::new();
        for e in nearby {
            if e.get_entity().entity_type.resource_name == "painting"
                && let Some(m) = e.mob()
                && let Some((_, v)) = variants.get_index(m.animal.lock().await.rotation as usize)
            {
                blocked.extend(tiles(e.get_entity().pos.load(), face, v.width, v.height));
            } else {
                blocked.insert(e.get_entity().block_pos.load());
            }
        }
        let mut choices = Vec::new();
        let mut best = 0;
        let mut valid = std::collections::HashMap::new();
        'variant: for (i, (name, v)) in variants.iter().enumerate() {
            let area = v.width * v.height;
            if area < best || !allowed.contains(&name.as_str()) {
                continue;
            }
            let dx = if v.width % 2 == 0 { 0.5 } else { 0. };
            let center = base.add_raw(
                dx * side.x,
                if v.height % 2 == 0 { 0.5 } else { 0. },
                dx * side.z,
            );
            for cell in tiles(center, face, v.width, v.height) {
                let fits = if let Some(ok) = valid.get(&cell) {
                    *ok
                } else {
                    let ok = !blocked.contains(&cell)
                        && w.get_block_state(&cell).await.is_ok_and(|s| s.air)
                        && w.get_block_state(&cell.offset(face.opposite().to_offset()))
                            .await
                            .is_ok_and(|s| !s.collision_shapes.is_empty());
                    valid.insert(cell, ok);
                    ok
                };
                if !fits {
                    continue 'variant;
                }
            }
            if area > best {
                best = area;
                choices.clear();
            }
            choices.push((i, center));
        }
        if choices.is_empty() {
            return;
        }
        let (idx, pos) = choices[rand::random::<usize>() % choices.len()];
        let t = mob::from_type(EntityType::PAINTING, pos, &w).await;
        let Some(m) = t.mob() else { return };
        if !painting_bounds(t.get_entity(), idx, face) {
            return;
        }
        m.animal.lock().await.rotation = idx as i32;
        t.get_entity().spawn_data.store(face as i32, Relaxed);
        if self.consume_one(slot, s, None).await
            && !w.spawn_entity(t).await
            && self.gamemode.load() == GameMode::Survival
        {
            let mut refund = s.clone();
            refund.item_count = 1;
            self.return_stack(refund).await;
        }
    }
}

impl MobEntity {
    pub(crate) async fn sync_wolf_armor(&self, animal: &Animal) {
        self.living_entity
            .send_equipment_changes(&[(
                EquipmentSlot::Body,
                animal.gear[4]
                    .clone()
                    .unwrap_or(ItemStack::new(0, Item::AIR)),
            )])
            .await;
    }
    pub(super) async fn wolf_guard(
        &self,
        amount: f32,
        kind: pumpkin_data::damage::DamageType,
    ) -> Option<bool> {
        use super::survival::{durability_limit, get_item_damage, set_item_damage};
        use pumpkin_data::tag::{RegistryKey, get_tag_values};
        if get_tag_values(RegistryKey::DamageType, "minecraft:bypasses_wolf_armor").is_some_and(
            |tags| {
                tags.iter()
                    .any(|s| pumpkin_data::damage::DamageType::from_name(s) == Some(kind))
            },
        ) {
            return None;
        }
        let mut a = self.animal.lock().await;
        let armor = a.gear[4].as_mut()?;
        let l = &self.living_entity;
        let Some(loss) = l
            .adjust_damage(amount, kind)
            .await
            .and_then(|v| l.damage_after_cooldown(v))
        else {
            return Some(false);
        };
        let Some(max) = durability_limit(armor) else {
            return Some(true);
        };
        let old = get_item_damage(armor);
        let next = old.saturating_add(loss.ceil() as u32);
        let stage = |n: u32| {
            [0.05, 0.32, 0.69]
                .iter()
                .filter(|&&x| n as f64 >= x * f64::from(max))
                .count()
        };
        let sound = if next >= max {
            a.gear[4] = None;
            Sound::ItemWolfArmorBreak
        } else {
            set_item_damage(armor, next);
            if stage(old) != stage(next) {
                Sound::ItemWolfArmorCrack
            } else {
                Sound::ItemWolfArmorDamage
            }
        };
        l.entity.play_sound(sound).await;
        self.sync_wolf_armor(&a).await;
        Some(true)
    }
}
