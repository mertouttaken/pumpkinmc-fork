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

fn instrument(
    stack: &ItemStack,
) -> Option<(
    pumpkin_protocol::IdOr<pumpkin_protocol::SoundEvent>,
    i32,
    f32,
)> {
    use super::potions::read_int;
    use pumpkin_protocol::{IdOr, SoundEvent, codec::identifier::Identifier};
    fn float(data: &mut &[u8]) -> Option<f32> {
        let value = f32::from_be_bytes(data.get(..4)?.try_into().ok()?);
        *data = &data[4..];
        (value.is_finite() && value > 0.).then_some(value)
    }
    let registry = &pumpkin_registry::SYNCED_REGISTRIES.instrument;
    let mut data = stack
        .patch
        .added
        .iter()
        .find(|x| x.0 == 50)
        .map(|x| x.1.as_slice());
    let id = match data.as_mut() {
        Some(bytes) => Some(read_int(bytes)?),
        None => None,
    };
    let (sound, seconds, range) = if id == Some(0) {
        let mut bytes = data?;
        let sound = match read_int(&mut bytes)? {
            0 => {
                let len = usize::try_from(read_int(&mut bytes)?).ok()?;
                let name = std::str::from_utf8(bytes.get(..len)?).ok()?;
                bytes = &bytes[len..];
                let (ns, path) = name.split_once(':').unwrap_or(("minecraft", name));
                let (&flag, rest) = bytes.split_first()?;
                bytes = rest;
                let fixed = match flag {
                    0 => None,
                    1 => Some(float(&mut bytes)?),
                    _ => return None,
                };
                IdOr::Value(SoundEvent {
                    sound_name: Identifier {
                        namespace: ns.into(),
                        path: path.into(),
                    },
                    range: fixed,
                })
            }
            n => IdOr::Id(u32::try_from(n).ok()?.checked_sub(1)?),
        };
        (sound, float(&mut bytes)?, float(&mut bytes)?)
    } else {
        let entry = if let Some(n) = id {
            registry
                .get_index(usize::try_from(n).ok()?.checked_sub(1)?)?
                .1
        } else {
            registry.get("ponder_goat_horn")?
        };
        let event = Sound::from_name(entry.sound_event.trim_start_matches("minecraft:"))?;
        (IdOr::Id(event as u32), entry.use_duration, entry.range)
    };
    Some((
        sound,
        ((seconds * 20.) as i32).clamp(1, 72000),
        range.min(4096.),
    ))
}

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
    left: i32,
    brush: Option<(BlockPos, i32)>,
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

    pub async fn return_stack(&self, mut stack: ItemStack) {
        let mut inv = self.inventory.lock().await;
        while let Some(slot) = inv.insert_returned(&mut stack) {
            self.sync_inventory_slot(&mut inv, slot).await;
        }
        drop(inv);
        if stack.item_count > 0 && !self.drop_inventory_stack(stack.clone()).await {
            // Only the unplaced remainder still belongs to the player.
            self.recovered_inputs.lock().await.push(stack);
        }
    }

    pub(crate) async fn consume_one(
        &self,
        slot: usize,
        stack: &ItemStack,
        remainder: Option<Item>,
    ) -> bool {
        self.debit_one(slot, stack, remainder).await.is_some()
    }

    // None rejects a changed hand. Some(false) means creative placement with
    // nothing to refund, even when the game mode changes during placement.
    pub(crate) async fn debit_one(
        &self,
        slot: usize,
        stack: &ItemStack,
        remainder: Option<Item>,
    ) -> Option<bool> {
        let mut inv = self.inventory.lock().await;
        if slot != SLOT_OFFHAND && slot != inv.get_selected_slot() {
            return None;
        }
        let Ok(current) = inv.get_slot(slot) else {
            return None;
        };
        if current.as_ref() != Some(stack) || current.as_ref().is_none_or(|s| s.item_count == 0) {
            return None;
        }
        if self.gamemode.load() == GameMode::Creative {
            return Some(false);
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
        Some(true)
    }

    pub(crate) async fn refund_placement(&self, slot: usize, stack: &ItemStack) {
        let mut inv = self.inventory.lock().await;
        let mut unit = stack.clone();
        unit.item_count = 1;
        if let Ok(current) = inv.get_slot(slot) {
            match current {
                Some(existing)
                    if existing == &unit
                        && existing.item_count < existing.item.components.max_stack_size =>
                {
                    existing.item_count += 1;
                }
                None => *current = Some(unit),
                _ => {
                    drop(inv);
                    self.return_stack(unit).await;
                    return;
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
        } else {
            drop(inv);
            self.return_stack(unit).await;
        }
    }

    pub async fn start_eating(&self, slot: usize, stack: &ItemStack) -> bool {
        if let Some((key, _)) = super::components::cooldown(
            stack,
            if stack.item.registry_key == "chorus_fruit" {
                20
            } else {
                0
            },
        ) && self.on_item_cooldown(key).await
        {
            return true;
        }
        let Some((_, _, always, left)) =
            super::components::food(stack, food(stack.item.registry_key))
        else {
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
                left: i32::from(left),
                brush: None,
            });
            drop(eating);
            self.hand_animation(if slot == SLOT_OFFHAND { 3 } else { 1 })
                .await;
        }
        true
    }

    pub(super) async fn hand_animation(&self, flags: i8) {
        let flags = if self.survival.spinning() {
            flags | 4
        } else {
            flags
        };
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
            if eat.left <= 0 {
                let done = self.brush_step(eat).await;
                if done {
                    active.take();
                    drop(active);
                    self.hand_animation(0).await;
                } else {
                    eat.left = 10;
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
        let Some((nutrition, saturation, _, _)) = super::components::food(&eat.stack, food(name))
        else {
            self.hand_animation(0).await;
            return;
        };
        let remainder = match name {
            "honey_bottle" | "potion" => Some(Item::GLASS_BOTTLE),
            "milk_bucket" => Some(Item::BUCKET),
            "beetroot_soup" | "suspicious_stew" | "rabbit_stew" | "mushroom_stew" => {
                Some(Item::BOWL)
            }
            _ => None,
        };
        if self.consume_one(eat.slot, &eat.stack, remainder).await {
            self.advancement_event("consume_item", name).await;
            self.increment_stat(
                crate::net::progression::STAT_USED,
                i32::from(eat.stack.item.id),
                1,
            )
            .await;
            let h = &self.hunger_manager;
            let level = (h.level.load() + nutrition).min(20);
            h.level.store(level);
            h.saturation
                .store((h.saturation.load() + saturation).min(level as f32));
            self.begin_stack_cooldown(&eat.stack, if name == "chorus_fruit" { 20 } else { 0 })
                .await;
            if name == "chorus_fruit" {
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
            // Default on_consume_effects from the 1.21.4 item registry.
            // Roll once only after the inventory debit succeeded.
            use pumpkin_data::entity::EffectType;
            match name {
                "rotten_flesh" if rand::random::<f32>() < 0.8 => {
                    self.receive_effect(EffectType::Hunger, 600, 0, 1.).await
                }
                "chicken" if rand::random::<f32>() < 0.3 => {
                    self.receive_effect(EffectType::Hunger, 600, 0, 1.).await
                }
                "spider_eye" => self.receive_effect(EffectType::Poison, 100, 0, 1.).await,
                "poisonous_potato" if rand::random::<f32>() < 0.6 => {
                    self.receive_effect(EffectType::Poison, 100, 0, 1.).await
                }
                "honey_bottle" => {
                    let mut effects = self.living_entity.active_effects.lock().await;
                    let removed = effects.remove(&EffectType::Poison).is_some();
                    self.living_entity
                        .has_effects
                        .store(!effects.is_empty(), Relaxed);
                    drop(effects);
                    if removed {
                        self.remove_visual(EffectType::Poison).await;
                    }
                }
                "pufferfish" => {
                    self.receive_effect(EffectType::Poison, 1200, 1, 1.).await;
                    self.receive_effect(EffectType::Hunger, 300, 2, 1.).await;
                    self.receive_effect(EffectType::Nausea, 300, 0, 1.).await;
                }
                "milk_bucket" => self.clear_potion_effects().await,
                "potion" | "suspicious_stew" => self.apply_drink(&eat.stack).await,
                _ => {}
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
        let Some(paid) = self.debit_one(slot, &stack, None).await else {
            return false;
        };
        let orig = stack.clone();
        stack.item_count = 1;
        let world = self.world().await;
        let pos = ground.unwrap_or_else(|| self.position());
        let entity = world.create_entity(pos, EntityType::FIREWORK_ROCKET);
        entity.spawn_data.store(self.entity_id() + 1, Relaxed);
        if !spawn_rocket(
            &world,
            entity,
            &stack,
            attached.then(|| self.entity_id()),
            false,
        )
        .await
        {
            if paid {
                self.refund_placement(slot, &orig).await;
            }
            return false;
        }
        true
    }
}
pub(super) async fn spawn_rocket(
    world: &Arc<crate::world::World>,
    entity: Entity,
    stack: &ItemStack,
    owner: Option<i32>,
    directed: bool,
) -> bool {
    let mut data = stack
        .patch
        .added
        .iter()
        .find(|(id, _)| *id == 56)
        .map_or(&[][..], |(_, v)| v.as_slice());
    let duration = super::potions::read_int(&mut data)
        .unwrap_or(1)
        .clamp(0, 255) as u8;
    let stars = super::potions::read_int(&mut data)
        .unwrap_or(0)
        .clamp(0, 256);
    let ttl = 10 * (1 + u32::from(duration))
        + u32::from(rand::random::<u8>() % 6 + rand::random::<u8>() % 7);
    let rocket = Arc::new(Rocket {
        entity,
        age: AtomicU32::new(0),
        ttl,
        stars,
        owner,
        directed,
    });
    if !world.spawn_entity(rocket.clone()).await {
        return false;
    }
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
    true
}

struct Rocket {
    stars: i32,
    directed: bool,
    entity: Entity,
    age: AtomicU32,
    ttl: u32,
    owner: Option<i32>,
}
impl Rocket {
    async fn nearby(&self, w: &crate::world::World) -> Vec<Arc<dyn EntityBase>> {
        let pos = self.entity.pos.load();
        let mut targets: Vec<_> = w
            .entities
            .read()
            .await
            .values()
            .filter(|t| {
                t.get_entity().pos.load().squared_distance_to_vec(pos) <= 36.
                    && t.get_living_entity().is_some_and(|l| l.health.load() > 0.)
            })
            .cloned()
            .collect();
        let shooter = self.entity.spawn_data.load(Relaxed) - 1;
        let pvp = shooter < 0
            || (pumpkin_config::advanced_config().pvp.enabled
                && w.gamerules.read().unwrap_or_else(|e| e.into_inner()).pvp);
        for player in w.nearby_player_list(pos, 6.).await {
            if (pvp || player.entity_id() == shooter)
                && matches!(
                    player.gamemode.load(),
                    GameMode::Survival | GameMode::Adventure
                )
                && player.living_entity.health.load() > 0.
            {
                targets.push(player);
            }
        }
        targets
    }
    async fn explode(&self, w: &crate::world::World) {
        use super::ai::goal::target_goal::visible;
        let pos = self.entity.pos.load();
        let power = 5. + 2. * self.stars as f32;
        let rocket_damage = self.stars > 0
            && pumpkin_config::advanced_config()
                .combat
                .firework_rocket_damage_enabled;
        if rocket_damage
            && crate::plugin::emit(crate::plugin::gameplay::PreEntityExplodeEvent {
                entity_id: self.entity.entity_id,
                position: pos,
                power,
                cancelled: false,
            })
            .await
            .cancelled
        {
            self.entity.remove().await;
            return;
        }
        w.send_entity_status(&self.entity, EntityStatus::ExplodeFireworkClient)
            .await;
        if rocket_damage {
            for target in self.nearby(w).await {
                let e = target.get_entity();
                let feet = e.pos.load();
                let distance = feet.squared_distance_to_vec(pos).sqrt();
                let attached = self.owner == Some(e.entity_id);
                let bounds = e.bounding_box.load();
                let middle = feet.add_raw(0., (bounds.max.y - bounds.min.y) * 0.5, 0.);
                if !attached
                    && (distance >= 5.
                        || (!visible(w, pos, feet).await && !visible(w, pos, middle).await))
                {
                    continue;
                }
                let amount = if attached {
                    power
                } else {
                    power * (1. - distance as f32 / 5.).sqrt()
                };
                if let Some(player) = w.get_player_by_id(e.entity_id).await {
                    player
                        .take_hit(amount, DamageType::FIREWORKS, false, Some(pos))
                        .await;
                } else {
                    target.damage(amount, DamageType::FIREWORKS).await;
                }
            }
        }
        self.entity.remove().await;
    }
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
            self.explode(&world).await;
        } else if let Some(owner) = self.owner {
            if let Some(player) = world.get_player_by_id(owner).await {
                self.entity.set_pos(player.position());
            } else {
                self.entity.remove().await;
            }
        } else {
            let v = if self.directed {
                self.entity.velocity.load()
            } else {
                Vector3::new(0., 0.05 * (1. + f64::from(age)), 0.)
            };
            let start = self.entity.pos.load();
            let end = start.add(&v);
            let mut hit = 1.1_f64;
            if self.stars > 0 {
                let shooter = self.entity.spawn_data.load(Relaxed) - 1;
                for target in self.nearby(&world).await {
                    let e = target.get_entity();
                    if age < 3 && e.entity_id == shooter {
                        continue;
                    }
                    if let Some(t) = super::ai::goal::target_goal::segment_entry(
                        start,
                        end,
                        &e.bounding_box.load().expand(0.125, 0.125, 0.125),
                    ) {
                        hit = hit.min(t);
                    }
                }
            }
            let steps = (v.length() * 5.).ceil().max(1.) as usize;
            let mut pos = start;
            for i in 1..=steps {
                let t = (i as f64 / steps as f64).min(hit);
                let next = start.add(&v.multiply(t, t, t));
                let at = BlockPos::floored(next.x, next.y, next.z);
                let Some(state) = super::ai::path::loaded_state(&world, at)
                    .await
                    .and_then(|id| world.get_state_by_id(id).ok())
                else {
                    self.entity.remove().await;
                    return;
                };
                let blocked = !state.collision_shapes.is_empty()
                    && !super::ai::goal::target_goal::visible(&world, pos, next).await;
                if !blocked {
                    pos = next;
                }
                if blocked || t >= hit {
                    self.entity
                        .sync_motion(pos, v, self.entity.yaw.load(), self.entity.pitch.load())
                        .await;
                    self.explode(&world).await;
                    return;
                }
            }
            self.entity
                .sync_motion(pos, v, self.entity.yaw.load(), self.entity.pitch.load())
                .await;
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
                let Some((sound, ticks, range)) = instrument(s) else {
                    return;
                };
                if !self.begin_stack_cooldown(s, ticks).await {
                    return;
                }
                let pos = self.position();
                let packet = pumpkin_protocol::client::play::CSoundEffect::new(
                    sound,
                    pumpkin_data::sound::SoundCategory::Players,
                    &pos,
                    range / 16.,
                    1.,
                    rand::random(),
                );
                for listener in w.nearby_player_list(pos, f64::from(range)).await.iter() {
                    listener.client.enqueue_packet(&packet).await;
                }
                ticks
            }
            "spyglass" => {
                entity.play_sound(Sound::ItemSpyglassUse).await;
                1
            }
            "brush" => {
                let Some((pos, face)) = at else { return };
                let Ok(block) = w.get_block(&pos).await else {
                    return;
                };
                if !matches!(block.name, "suspicious_sand" | "suspicious_gravel") {
                    return;
                }
                brush = Some((pos, face));
                10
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
        let Some((pos, face)) = eat.brush else {
            return true;
        };
        let w = self.world().await;
        if !self.can_interact_with_block_at(&pos, 0.5)
            || !self.aiming_at(&w, pos).await
            || !matches!(
                self.gamemode.load(),
                GameMode::Survival | GameMode::Creative
            )
        {
            return true;
        }
        let Some(outcome) = w.brush_stroke(pos, face).await else {
            return true;
        };
        if let Some(item) = outcome.drop_item {
            self.wear(eat.slot, &eat.stack).await;
            crate::block::drop_stack(&w, &outcome.drop_pos, item).await;
        }
        outcome.done
    }
    async fn chorus_teleport(&self) {
        let w = self.world().await;
        let from = self.position();
        let e = &self.living_entity.entity;
        let radius = pumpkin_config::advanced_config()
            .gameplay
            .chorus_fruit_teleport_radius
            .round()
            .clamp(1.0, 64.0) as i32;
        let span = (radius * 2).max(1) as u32;
        for _ in 0..16 {
            let delta = || (rand::random::<u32>() % span) as i32 - radius;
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
                if let Some(me) = w.get_player_by_id(self.entity_id()).await
                    && me.gamemode.load() != GameMode::Spectator
                    && me.living_entity.health.load() > 0.0
                {
                    w.play_sound(
                        Sound::ItemChorusFruitTeleport,
                        pumpkin_data::sound::SoundCategory::Players,
                        &from,
                    )
                    .await;
                    self.living_entity.fall_distance.store(0.);
                    me.clone()
                        .request_teleport(dest, e.yaw.load(), e.pitch.load())
                        .await;
                    crate::world::chunker::update_position(&me).await;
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
