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
use pumpkin_util::{
    GameMode,
    math::{position::BlockPos, vector3::Vector3},
};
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
        "ominous_bottle" | "potion" | "milk_bucket" => (0, 0.0, true, 32),
        _ => return None,
    })
}

pub struct Eating {
    slot: usize,
    stack: ItemStack,
    left: u8,
    brush: Option<(BlockPos, u16, Item, i32)>,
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
        if stack.item.registry_key == "chorus_fruit" && self.on_item_cooldown("chorus_fruit").await
        {
            return true;
        }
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
                brush: None,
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
        let old = self.eating.lock().await.take();
        if let Some(old) = old {
            if old.stack.item.id == Item::SPYGLASS.id {
                self.living_entity
                    .entity
                    .play_sound(Sound::ItemSpyglassStopUsing)
                    .await;
            }
            if let Some((pos, id, _, _)) = old.brush {
                self.reset_dust(pos, id).await;
            }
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
            drop(active);
            self.stop_eating().await;
            return;
        }
        if eat.stack.item.id == Item::SPYGLASS.id {
            return;
        }
        eat.left -= 1;
        if eat.brush.is_some() {
            if eat.left % 10 == 0 {
                let done = self.brush_step(eat).await;
                if done {
                    active.take();
                    drop(active);
                    self.hand_animation(0).await;
                }
            }
            return;
        }
        if eat.stack.item.id == Item::GOAT_HORN.id {
            if eat.left == 0 {
                active.take();
                drop(active);
                self.hand_animation(0).await;
            }
            return;
        }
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
            if name == "chorus_fruit" && self.begin_cooldown("chorus_fruit", 20).await {
                self.chorus_teleport().await;
            }
            if name == "ominous_bottle" {
                let amp = eat
                    .stack
                    .patch
                    .added
                    .iter()
                    .find(|x| x.0 == 51)
                    .and_then(|x| x.1.first())
                    .copied()
                    .unwrap_or(0)
                    .min(4);
                self.receive_effect(pumpkin_data::entity::EffectType::BadOmen, 120000, amp, 1.)
                    .await;
            }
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
        let world = self.world().await;
        let pos = ground.unwrap_or_else(|| self.position());
        let entity = world.create_entity(pos, EntityType::FIREWORK_ROCKET);
        spawn_rocket(
            &world,
            entity,
            &stack,
            attached.then(|| self.entity_id()),
            false,
        )
        .await;
        true
    }
}
pub(super) async fn spawn_rocket(
    world: &Arc<crate::world::World>,
    entity: Entity,
    stack: &ItemStack,
    owner: Option<i32>,
    directed: bool,
) {
    let duration = stack
        .patch
        .added
        .iter()
        .find(|(id, _)| *id == 56)
        .and_then(|(_, data)| data.first())
        .copied()
        .unwrap_or(1)
        .min(3);
    let ttl = 10 * (1 + u32::from(duration))
        + u32::from(rand::random::<u8>() % 6 + rand::random::<u8>() % 7);
    let rocket = Arc::new(Rocket {
        entity,
        age: AtomicU32::new(0),
        ttl,
        owner,
        directed,
    });
    world.spawn_entity(rocket.clone()).await;
    rocket
        .entity
        .send_meta_data(&[Metadata::new(8, MetaDataType::ItemStack, Slot::from(stack))])
        .await;
    if directed {
        rocket
            .entity
            .send_meta_data(&[Metadata::new(10, MetaDataType::Boolean, true)])
            .await;
    }
    if let Some(owner) = owner {
        rocket
            .entity
            .send_meta_data(&[Metadata::new(
                9,
                MetaDataType::OptionalInt,
                VarInt(owner + 1),
            )])
            .await;
    }
    rocket
        .entity
        .play_sound(Sound::EntityFireworkRocketLaunch)
        .await;
}

struct Rocket {
    directed: bool,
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
        } else if self.directed {
            let v = self.entity.velocity.load();
            // Crossbow rockets can travel more than a block in a single tick.
            let steps = (v.length() * 5.).ceil().max(1.) as usize;
            let scale = 1. / steps as f64;
            let step = v.multiply(scale, scale, scale);
            let mut pos = self.entity.pos.load();
            for _ in 0..steps {
                let next = pos.add(&step);
                let at = BlockPos::floored(next.x, next.y, next.z);
                let Ok(state) = world.get_block_state(&at).await else {
                    self.entity.remove().await;
                    return;
                };
                if !state.collision_shapes.is_empty() {
                    self.entity
                        .sync_motion(pos, v, self.entity.yaw.load(), self.entity.pitch.load())
                        .await;
                    world
                        .send_entity_status(&self.entity, EntityStatus::ExplodeFireworkClient)
                        .await;
                    self.entity.remove().await;
                    return;
                }
                pos = next;
            }
            self.entity
                .sync_motion(pos, v, self.entity.yaw.load(), self.entity.pitch.load())
                .await;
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

impl Player {
    pub(crate) async fn hold_tool(&self, slot: usize, s: &ItemStack, at: Option<(BlockPos, i32)>) {
        if self.survival.blocking.load(Relaxed) || self.draw.lock().await.is_some() {
            return;
        }
        let mut active = self.eating.lock().await;
        if active.is_some() {
            return;
        }
        let entity = &self.living_entity.entity;
        let w = self.world().await;
        let mut brush = None;
        let left = match s.item.registry_key {
            "goat_horn" => {
                let instruments = &pumpkin_registry::SYNCED_REGISTRIES.instrument;
                let instrument = if let Some((_, v)) = s.patch.added.iter().find(|x| x.0 == 50) {
                    v.first()
                        .and_then(|n| n.checked_sub(1))
                        .and_then(|id| instruments.get_index(id as usize))
                        .map(|(_, i)| i)
                } else {
                    instruments.get("ponder_goat_horn")
                };
                let Some(sound) = instrument
                    .and_then(|i| Sound::from_name(i.sound_event.trim_start_matches("minecraft:")))
                else {
                    return;
                };
                if !self.begin_cooldown("goat_horn", 140).await {
                    return;
                }
                let pos = self.position();
                for listener in w.get_nearby_players(pos, 256.).await.values() {
                    listener
                        .play_sound(
                            sound as u16,
                            pumpkin_data::sound::SoundCategory::Players,
                            &pos,
                            16.,
                            1.,
                            rand::random(),
                        )
                        .await;
                }
                140
            }
            "spyglass" => {
                entity.play_sound(Sound::ItemSpyglassUse).await;
                1
            }
            "brush" => {
                let Some((pos, face)) = at else { return };
                let Ok((block, state)) = w.get_block_and_block_state(&pos).await else {
                    return;
                };
                let loot = match block.name {
                    "suspicious_sand" => [
                        "angler_pottery_sherd",
                        "shelter_pottery_sherd",
                        "snort_pottery_sherd",
                        "sniffer_egg",
                        "coal",
                        "wheat",
                        "emerald",
                        "brick",
                    ],
                    "suspicious_gravel" => [
                        "burn_pottery_sherd",
                        "friend_pottery_sherd",
                        "host_armor_trim_smithing_template",
                        "raiser_armor_trim_smithing_template",
                        "coal",
                        "wheat",
                        "emerald",
                        "brick",
                    ],
                    _ => return,
                };
                // Releasing and restarting the brush must not reroll the preview.
                use std::hash::{Hash, Hasher};
                let mut hash = std::collections::hash_map::DefaultHasher::new();
                (w.level.seed.0, pos, block.name).hash(&mut hash);
                let Some(item) = Item::from_registry_key(loot[hash.finish() as usize % loot.len()])
                else {
                    return;
                };
                brush = Some((pos, state.id, item, face));
                100
            }
            _ => return,
        };
        *active = Some(Eating {
            slot,
            stack: s.clone(),
            left,
            brush,
        });
        drop(active);
        self.hand_animation(if slot == SLOT_OFFHAND { 3 } else { 1 })
            .await;
    }
    async fn reset_dust(&self, pos: BlockPos, id: u16) {
        if let Some(b) = pumpkin_data::block::Block::from_state_id(id) {
            let next = crate::block::fixtures::state(&b, id, &[("dusted", "0")]);
            if next != id {
                self.world()
                    .await
                    .replace_block_state(&pos, id, next, crate::world::BlockFlags::NOTIFY_ALL)
                    .await;
            }
        }
    }
    async fn aiming_at(&self, w: &crate::world::World, pos: BlockPos) -> bool {
        let e = &self.living_entity.entity;
        let yaw = f64::from(e.yaw.load()).to_radians();
        let pitch = f64::from(e.pitch.load()).to_radians();
        let eye = self.position().add_raw(
            0.,
            if e.sneaking.load(Relaxed) {
                1.27
            } else {
                f64::from(e.standing_eye_height)
            },
            0.,
        );
        let mut last = None;
        for step in 0..=96 {
            let dist = f64::from(step) / 16.;
            let at = BlockPos::floored(
                eye.x - yaw.sin() * pitch.cos() * dist,
                eye.y - pitch.sin() * dist,
                eye.z + yaw.cos() * pitch.cos() * dist,
            );
            if at == pos {
                return true;
            }
            if last != Some(at)
                && !w
                    .get_block_state(&at)
                    .await
                    .is_ok_and(|s| s.collision_shapes.is_empty())
            {
                return false;
            }
            last = Some(at);
        }
        false
    }
    async fn brush_step(&self, eat: &mut Eating) -> bool {
        use pumpkin_data::block::Block;
        let Some((pos, id, loot, face)) = &mut eat.brush else {
            return true;
        };
        let w = self.world().await;
        if !self.can_interact_with_block_at(pos, 0.5)
            || !self.aiming_at(&w, *pos).await
            || !matches!(
                self.gamemode.load(),
                GameMode::Survival | GameMode::Creative
            )
        {
            self.reset_dust(*pos, *id).await;
            return true;
        }
        let Ok((block, current)) = w.get_block_and_block_state(pos).await else {
            return true;
        };
        if current.id != *id {
            return true;
        }
        let sand = block.name == "suspicious_sand";
        let done = eat.left == 0;
        let next = if done {
            if sand {
                Block::SAND.default_state_id
            } else {
                Block::GRAVEL.default_state_id
            }
        } else {
            let stage = match eat.left {
                80.. => "1",
                50.. => "2",
                _ => "3",
            };
            crate::block::fixtures::state(&block, *id, &[("dusted", stage)])
        };
        if next != *id
            && !w
                .replace_block_state(pos, *id, next, crate::world::BlockFlags::NOTIFY_ALL)
                .await
        {
            return true;
        }
        *id = next;
        if !done && let Some(kind) = current.block_entity_type {
            use pumpkin_nbt::compound::NbtCompound;
            let mut item = NbtCompound::new();
            item.put_string("id", format!("minecraft:{}", loot.registry_key));
            item.put_int("count", 1);
            let mut tag = NbtCompound::new();
            tag.put("item", pumpkin_nbt::tag::NbtTag::Compound(item));
            tag.put_int("hit_direction", *face);
            let data = pumpkin_nbt::Nbt::new(String::new(), tag).write_unnamed();
            w.broadcast_packet_all(&pumpkin_protocol::client::play::CBlockEntityData::new(
                *pos,
                (kind as i32).into(),
                data.to_vec().into_boxed_slice(),
            ))
            .await;
        }
        let sound = match (sand, done) {
            (true, false) => Sound::ItemBrushBrushingSand,
            (false, false) => Sound::ItemBrushBrushingGravel,
            (true, true) => Sound::ItemBrushBrushingSandComplete,
            _ => Sound::ItemBrushBrushingGravelComplete,
        };
        w.play_block_sound(sound, pumpkin_data::sound::SoundCategory::Blocks, *pos)
            .await;
        if done {
            self.wear(eat.slot, &eat.stack).await;
            crate::block::drop_stack(&w, &pos.up(), ItemStack::new(1, loot.clone())).await;
        }
        done
    }
    async fn chorus_teleport(&self) {
        let w = self.world().await;
        let from = self.position();
        let e = &self.living_entity.entity;
        for _ in 0..16 {
            let delta = || i32::from(rand::random::<u8>() % 16) - 8;
            let mut at = BlockPos::floored(from.x, from.y, from.z);
            at = BlockPos(at.0.add_raw(delta(), delta(), delta()));
            if !w.worldborder.lock().await.contains_block(&at)
                || w.level
                    .try_get_chunk(at.chunk_and_chunk_relative_position().0)
                    .is_none()
            {
                continue;
            }
            for _ in 0..16 {
                let Ok((ground, state)) = w.get_block_and_block_state(&at.down()).await else {
                    break;
                };
                if state.air {
                    at = at.down();
                    continue;
                }
                if !state.is_solid
                    || matches!(
                        ground.name,
                        "magma_block" | "cactus" | "campfire" | "soul_campfire" | "powder_snow"
                    )
                    || !w.get_block_state(&at).await.is_ok_and(|s| s.air)
                    || !w.get_block_state(&at.up()).await.is_ok_and(|s| s.air)
                {
                    break;
                }
                let dest = at.to_f64();
                if let Some(me) = w.get_player_by_id(self.entity_id()).await {
                    w.play_sound(
                        Sound::ItemChorusFruitTeleport,
                        pumpkin_data::sound::SoundCategory::Players,
                        &from,
                    )
                    .await;
                    self.living_entity.fall_distance.store(0.);
                    me.teleport(dest, e.yaw.load(), e.pitch.load()).await;
                    w.play_sound(
                        Sound::ItemChorusFruitTeleport,
                        pumpkin_data::sound::SoundCategory::Players,
                        &dest,
                    )
                    .await;
                }
                return;
            }
        }
    }
}
