use super::{EntityBase, effect::Effect, player::Player};
use crate::{server::Server, world::World};
use pumpkin_data::{
    damage::DamageType,
    entity::EffectType as E,
    item::Item,
    sound::{Sound, SoundCategory},
};
use pumpkin_protocol::client::play::{CRemoveMobEffect, CSetContainerProperty};
use pumpkin_util::GameMode;
use pumpkin_world::item::ItemStack;
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering::Relaxed},
};

// Java 1.21.4 potion registry IDs, distinct from the status effect registry.
fn recipe(base: u8, ingredient: &str) -> Option<u8> {
    Some(match (base, ingredient) {
        (0, "nether_wart") => 3,
        (0, "glowstone_dust") => 2,
        (0, "fermented_spider_eye") => 37,
        (
            0,
            "redstone"
            | "sugar"
            | "glistering_melon_slice"
            | "spider_eye"
            | "magma_cream"
            | "blaze_powder"
            | "ghast_tear"
            | "rabbit_foot",
        ) => 1,
        (3, "golden_carrot") => 4,
        (3, "rabbit_foot") => 8,
        (3, "magma_cream") => 11,
        (3, "sugar") => 13,
        (3, "turtle_helmet") => 19,
        (3, "pufferfish") => 22,
        (3, "glistering_melon_slice") => 24,
        (3, "spider_eye") => 28,
        (3, "ghast_tear") => 31,
        (3, "blaze_powder") => 34,
        (3, "phantom_membrane") => 40,
        (3, "breeze_rod") => 42,
        (3, "cobweb") => 43,
        (3, "slime_block") => 44,
        (3, "stone") => 45,
        (4 | 5, "fermented_spider_eye") => base + 2,
        (8 | 13, "fermented_spider_eye") => 16,
        (9 | 14, "fermented_spider_eye") => 17,
        (24 | 28 | 29, "fermented_spider_eye") => 26,
        (25 | 30, "fermented_spider_eye") => 27,
        (4 | 6 | 8 | 11 | 13 | 16 | 19 | 22 | 28 | 31 | 34 | 37 | 40, "redstone") => base + 1,
        (8 | 13 | 16 | 19 | 28 | 31 | 34, "glowstone_dust") => base + 2,
        (24 | 26, "glowstone_dust") => base + 1,
        _ => return None,
    })
}

fn brew(stack: &ItemStack, ingredient: &str) -> Option<ItemStack> {
    let mut out = stack.clone();
    match (stack.item.registry_key, ingredient) {
        ("potion", "gunpowder") => out.item = Item::SPLASH_POTION,
        ("splash_potion", "dragon_breath") => out.item = Item::LINGERING_POTION,
        ("potion" | "splash_potion" | "lingering_potion", _) => {
            let (_, data) = out.patch.added.iter_mut().find(|c| c.0 == 41)?;
            if data.first() != Some(&1) {
                return None;
            }
            let id = data.get_mut(1)?;
            *id = recipe(*id, ingredient)?;
        }
        _ => return None,
    }
    Some(out)
}
fn take_one(slot: &mut Option<ItemStack>) {
    if let Some(s) = slot {
        s.item_count = s.item_count.saturating_sub(1);
        if s.item_count == 0 {
            *slot = None;
        }
    }
}

impl World {
    pub async fn tick_brewing(&self, _server: &Server) {
        let stands: Vec<_> = {
            let all = self.open_containers.read().await;
            all.brewing_stands()
                .iter()
                .filter_map(|&key| {
                    let v = all.get(&key)?;
                    Some((
                        key,
                        v.get_location()?,
                        v.brewing_slots()?,
                        v.brew.clone(),
                        v.all_player_ids(),
                    ))
                })
                .collect()
        };
        for (key, pos, storage, progress, viewers) in stands {
            let mut contents = storage.lock().await;
            let mut slots = contents.all_slots();
            let mut state = progress.lock().await;
            let mut changed = false;
            if state.fuel == 0
                && slots[4]
                    .as_ref()
                    .is_some_and(|s| s.item.id == Item::BLAZE_POWDER.id)
            {
                state.fuel = 20;
                take_one(slots[4]);
                changed = true;
            }
            let ingredient = slots[3].as_ref().map(|s| s.item.registry_key).unwrap_or("");
            let id = slots[3].as_ref().map_or(0, |s| s.item.id);
            let valid = id != 0
                && slots[..3]
                    .iter()
                    .any(|s| s.as_ref().and_then(|v| brew(v, ingredient)).is_some());
            let mut finished = false;
            if state.ticks > 0 {
                if !valid || state.ingredient != id {
                    state.ticks = 0;
                } else {
                    state.ticks -= 1;
                    if state.ticks == 0 {
                        for slot in &mut slots[..3] {
                            if let Some(next) = slot.as_ref().and_then(|s| brew(s, ingredient)) {
                                **slot = Some(next);
                            }
                        }
                        take_one(slots[3]);
                        if ingredient == "dragon_breath" && slots[3].is_none() {
                            *slots[3] = Some(ItemStack::new(1, Item::GLASS_BOTTLE));
                        }
                        changed = true;
                        finished = true;
                    }
                }
            } else if valid && state.fuel > 0 {
                state.ticks = 400;
                state.ingredient = id;
                state.fuel -= 1;
            }
            let (ticks, fuel) = (state.ticks, state.fuel);
            drop(state);
            drop(slots);
            drop(contents);
            if finished {
                self.play_block_sound(Sound::BlockBrewingStandBrew, SoundCategory::Blocks, pos)
                    .await;
            }
            for viewer in viewers {
                if let Some(p) = self.get_player_by_id(viewer).await
                    && p.open_container.load() == Some(key)
                {
                    let window = p.inventory.lock().await.total_opened_containers;
                    if changed {
                        p.sync_shared_menu(self, key, &storage).await;
                    }
                    for (k, v) in [(0, ticks), (1, fuel)] {
                        p.client
                            .enqueue_packet(&CSetContainerProperty::new(window.into(), k, v))
                            .await;
                    }
                }
            }
        }
    }
}

fn potion(id: u8) -> Vec<(E, i32, u8)> {
    use E::*;
    let (kind, time, amp) = match id {
        4 | 5 => (NightVision, if id == 4 { 3600 } else { 9600 }, 0),
        6 | 7 => (Invisibility, if id == 6 { 3600 } else { 9600 }, 0),
        8..=10 => (
            JumpBoost,
            [3600, 9600, 1800][id as usize - 8],
            u8::from(id == 10),
        ),
        11 | 12 => (FireResistance, if id == 11 { 3600 } else { 9600 }, 0),
        13..=15 => (
            Speed,
            [3600, 9600, 1800][id as usize - 13],
            u8::from(id == 15),
        ),
        16..=18 => (
            Slowness,
            [1800, 4800, 400][id as usize - 16],
            if id == 18 { 3 } else { 0 },
        ),
        19..=21 => {
            let time = if id == 20 { 800 } else { 400 };
            return vec![
                (Slowness, time, if id == 21 { 5 } else { 3 }),
                (Resistance, time, if id == 21 { 3 } else { 2 }),
            ];
        }
        22 | 23 => (WaterBreathing, if id == 22 { 3600 } else { 9600 }, 0),
        24 | 25 => (InstantHealth, 1, id - 24),
        26 | 27 => (InstantDamage, 1, id - 26),
        28..=30 => (
            Poison,
            [900, 1800, 432][id as usize - 28],
            u8::from(id == 30),
        ),
        31..=33 => (
            Regeneration,
            [900, 1800, 450][id as usize - 31],
            u8::from(id == 33),
        ),
        34..=36 => (
            Strength,
            [3600, 9600, 1800][id as usize - 34],
            u8::from(id == 36),
        ),
        37 | 38 => (Weakness, if id == 37 { 1800 } else { 4800 }, 0),
        39 => (Luck, 6000, 0),
        40 | 41 => (SlowFalling, if id == 40 { 1800 } else { 4800 }, 0),
        42 => (WindCharged, 3600, 0),
        43 => (Weaving, 3600, 0),
        44 => (Oozing, 3600, 0),
        45 => (Infested, 3600, 0),
        _ => return vec![],
    };
    vec![(kind, time, amp)]
}

pub(super) fn read_int(data: &mut &[u8]) -> Option<i32> {
    let mut value = 0;
    for shift in (0..=28).step_by(7) {
        let (&b, rest) = data.split_first()?;
        *data = rest;
        value |= i32::from(b & 127) << shift;
        if b < 128 {
            return Some(value);
        }
    }
    None
}
static STATUS_EFFECT_TYPES: std::sync::LazyLock<Box<[Option<E>]>> =
    std::sync::LazyLock::new(|| {
        let names: Vec<String> =
            serde_json::from_str(include_str!("../../../assets/status_effects.json"))
                .expect("status_effects.json");
        names
            .into_iter()
            .map(|s| E::from_name(&s))
            .collect::<Vec<_>>()
            .into_boxed_slice()
    });

fn effects(stack: &ItemStack) -> Vec<(E, i32, u8)> {
    let mut result = Vec::new();
    for (kind, bytes) in &stack.patch.added {
        let mut data = bytes.as_slice();
        if *kind == 41 {
            append_potion_effects(bytes, &mut result);
        }
        if *kind == 42 {
            for _ in 0..read_int(&mut data).unwrap_or_default().min(64) {
                let (Some(id), Some(duration)) = (read_int(&mut data), read_int(&mut data)) else {
                    break;
                };
                if let Some(effect) = STATUS_EFFECT_TYPES.get(id as usize).copied().flatten() {
                    result.push((effect, duration, 0));
                }
            }
        }
    }
    result
}

impl Player {
    pub(crate) async fn remove_visual(&self, kind: E) {
        if matches!(kind, E::Invisibility | E::Glowing) {
            self.living_entity.sync_effect_flags().await;
        }
        if kind == E::HealthBoost {
            self.sync_player_attributes().await;
            let cap = self.max_health();
            if self.living_entity.health.load() > cap {
                self.set_health(cap).await;
            }
        }
        self.client
            .enqueue_packet(&CRemoveMobEffect {
                entity_id: self.entity_id().into(),
                effect_id: (kind as i32).into(),
            })
            .await;
    }
    pub async fn sync_absorption(&self, n: f32) {
        use pumpkin_protocol::client::play::{MetaDataType, Metadata};
        self.absorption.store(n);
        self.living_entity
            .entity
            .send_meta_data(&[Metadata::new(15, MetaDataType::Float, n)])
            .await;
    }
    pub async fn apple(&self, rare: bool) {
        self.receive_effect(E::Regeneration, if rare { 400 } else { 100 }, 1, 1.)
            .await;
        self.receive_effect(E::Absorption, 2400, if rare { 3 } else { 0 }, 1.)
            .await;
        self.sync_absorption(self.absorption.load().max(if rare { 16. } else { 4. }))
            .await;
        if rare {
            self.receive_effect(E::FireResistance, 6000, 0, 1.).await;
            self.receive_effect(E::Resistance, 6000, 0, 1.).await;
        }
    }
    pub async fn clear_potion_effects(&self) {
        self.sync_absorption(0.).await;
        if !self.living_entity.has_effects.load(Relaxed) {
            return;
        }
        let kinds: Vec<_> = {
            let mut active = self.living_entity.active_effects.lock().await;
            self.living_entity.health_bonus.store(0.);
            let list = active.drain().map(|(e, _)| e).collect();
            self.living_entity.has_effects.store(false, Relaxed);
            list
        };
        for kind in kinds {
            self.remove_visual(kind).await;
        }
    }
    pub async fn apply_drink(&self, stack: &ItemStack) {
        for (kind, time, amp) in effects(stack) {
            self.receive_effect(kind, time, amp, 1.).await;
        }
    }
    pub(crate) async fn receive_effect(&self, kind: E, time: i32, amp: u8, scale: f32) {
        if self.living_entity.health.load() <= 0.0 || self.gamemode.load() == GameMode::Spectator {
            return;
        }
        match kind {
            E::InstantHealth => {
                self.set_health(
                    (self.living_entity.health.load() + (4u32 << amp.min(6)) as f32 * scale)
                        .min(self.max_health()),
                )
                .await
            }
            E::InstantDamage => {
                if self.gamemode.load() != GameMode::Creative {
                    self.damage((6u32 << amp.min(6)) as f32 * scale, DamageType::MAGIC)
                        .await;
                }
            }
            E::Saturation => {
                self.hunger_manager
                    .level
                    .store((self.hunger_manager.level.load() + 1 + u32::from(amp)).min(20));
                self.send_health().await;
            }
            _ => {
                // try_add_effect already compares amplifier and infinite durations under one lock.
                let duration = if time == -1 {
                    -1
                } else {
                    (time as f32 * scale).round() as i32
                };
                self.add_effect(
                    Effect {
                        r#type: kind,
                        duration,
                        amplifier: amp,
                        ambient: false,
                        show_particles: true,
                        show_icon: true,
                    },
                    false,
                )
                .await;
            }
        }
    }
    pub async fn tick_potions(&self) {
        if !self.living_entity.has_effects.load(Relaxed) {
            return;
        }
        let mut active = self.living_entity.active_effects.lock().await;
        if active.is_empty() {
            self.living_entity.has_effects.store(false, Relaxed);
            return;
        }
        let mut expired = vec![];
        let mut heal = false;
        let mut poison = false;
        let mut wither = false;
        active.retain(|kind, e| {
            // Infinite effects have no countdown to drive their periodic actions.
            let clock = if e.duration == -1 {
                self.tick_counter.load(Relaxed)
            } else {
                e.duration
            };
            let interval = |base: i32| (base >> e.amplifier.min(7)).max(1);
            match kind {
                E::Regeneration => heal = clock % interval(50) == 0,
                E::Poison => poison = clock % interval(25) == 0,
                E::Wither => wither = clock % interval(40) == 0,
                E::Hunger => self
                    .hunger_manager
                    .add_exhausten(0.005 * (1. + f32::from(e.amplifier))),
                _ => {}
            }
            if e.duration > 0 {
                e.duration -= 1;
            }
            if e.duration == 0 {
                if *kind == E::HealthBoost {
                    self.living_entity.health_bonus.store(0.);
                }
                expired.push(*kind);
                false
            } else {
                true
            }
        });
        self.living_entity
            .has_effects
            .store(!active.is_empty(), Relaxed);
        drop(active);
        for k in expired {
            if k == E::Absorption {
                self.sync_absorption(0.).await;
            }
            self.remove_visual(k).await;
        }
        let hp = self.living_entity.health.load();
        if hp <= 0. {
            return;
        }
        if heal && hp < self.max_health() {
            self.set_health((hp + 1.).min(self.max_health())).await;
        }
        if (wither || (poison && hp > 1.)) && self.gamemode.load() != GameMode::Creative {
            self.damage(1., DamageType::MAGIC).await;
        }
    }
}

use super::{Entity, living::LivingEntity};
use pumpkin_data::entity::EntityType;
use pumpkin_protocol::{
    client::play::{MetaDataType, Metadata},
    codec::slot::Slot,
};
use pumpkin_util::math::{position::BlockPos, vector3::Vector3};

struct Bottle {
    entity: Entity,
    age: AtomicU32,
    owner: i32,
    stack: ItemStack,
    cloud: bool,
}
impl Player {
    pub async fn throw_potion(&self, slot: usize, stack: ItemStack) {
        let Some(paid) = self.debit_one(slot, &stack, None).await else {
            return;
        };
        let world = self.world().await;
        let e = &self.living_entity.entity;
        let pitch = f64::from(e.pitch.load() - 20.).to_radians();
        let yaw = f64::from(e.yaw.load()).to_radians();
        let xp = stack.item.id == Item::EXPERIENCE_BOTTLE.id;
        let bottle = world.create_entity(
            self.position().add_raw(0., 1.5, 0.),
            if xp {
                EntityType::EXPERIENCE_BOTTLE
            } else {
                EntityType::POTION
            },
        );
        let speed = if xp { 0.7 } else { 0.5 };
        bottle.spawn_data.store(self.entity_id(), Relaxed);
        bottle.velocity.store(Vector3::new(
            -yaw.sin() * pitch.cos() * speed,
            -pitch.sin() * speed,
            yaw.cos() * pitch.cos() * speed,
        ));
        if !launch_bottle(&world, bottle, self.entity_id(), stack.clone()).await && paid {
            self.refund_placement(slot, &stack).await;
        }
    }
}
pub(super) async fn launch_bottle(
    world: &Arc<World>,
    bottle: Entity,
    owner: i32,
    stack: ItemStack,
) -> bool {
    let mut stack = stack;
    stack.item_count = 1;
    let projectile = Arc::new(Bottle {
        entity: bottle,
        age: AtomicU32::new(0),
        owner,
        stack,
        cloud: false,
    });
    if !world.spawn_entity(projectile.clone()).await {
        return false;
    }
    projectile
        .entity
        .send_meta_data(&[Metadata::new(
            8,
            MetaDataType::ItemStack,
            Slot::from(&projectile.stack),
        )])
        .await;
    projectile
        .entity
        .play_sound(if projectile.stack.item.id == Item::EXPERIENCE_BOTTLE.id {
            Sound::EntityExperienceBottleThrow
        } else {
            Sound::EntitySplashPotionThrow
        })
        .await;
    true
}
#[async_trait::async_trait]
impl EntityBase for Bottle {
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
        let w = self.entity.world.read().await.clone();
        let age = self.age.fetch_add(1, Relaxed);
        let mut pos = self.entity.pos.load();
        let radius = if self.cloud {
            if age >= 610 {
                self.entity.remove().await;
                return;
            }
            if age < 10 || age % 20 != 10 {
                return;
            }
            let radius = 3. - (age - 10) as f32 / 200.;
            self.entity
                .send_meta_data(&[Metadata::new(8, MetaDataType::Float, radius)])
                .await;
            f64::from(radius)
        } else {
            if age > 160 {
                self.entity.remove().await;
                return;
            }
            let v = self.entity.velocity.load();
            // A dispenser can throw a bottle through a full block in one tick.
            let steps = (v.length() * 4.).ceil().max(1.) as usize;
            let scale = 1. / steps as f64;
            let step = v.multiply(scale, scale, scale);
            let mut impact = None;
            for _ in 0..steps {
                let next = pos.add(&step);
                let at = BlockPos::floored(next.x, next.y, next.z);
                let Ok(state) = w.get_block_state(&at).await else {
                    self.entity.remove().await;
                    return;
                };
                if !state.collision_shapes.is_empty() {
                    impact = Some(at);
                    break;
                }
                pos = next;
                let touches = |e: &Entity| {
                    (e.entity_id != self.owner || age > 5)
                        && e.bounding_box.load().squared_magnitude(next) < 0.04
                };
                if w.players.read().await.values().any(|p| {
                    p.gamemode.load() != GameMode::Spectator
                        && p.living_entity.health.load() > 0.0
                        && touches(&p.living_entity.entity)
                }) || w
                    .entities
                    .read()
                    .await
                    .values()
                    .any(|e| e.get_living_entity().is_some() && touches(e.get_entity()))
                {
                    impact = Some(at);
                    break;
                }
            }
            let Some(at) = impact else {
                self.entity.teleport(pos, 0., 0.).await;
                self.entity
                    .velocity
                    .store(v.multiply(0.99, 0.99, 0.99).add_raw(0., -0.05, 0.));
                return;
            };
            if self.stack.item.id == Item::EXPERIENCE_BOTTLE.id {
                self.entity.play_sound(Sound::EntitySplashPotionBreak).await;
                self.entity.remove().await;
                let amount = 3 + rand::random::<u32>() % 5 + rand::random::<u32>() % 5;
                super::experience_orb::ExperienceOrbEntity::spawn(&w, pos, amount).await;
                return;
            }
            if self
                .stack
                .patch
                .added
                .iter()
                .any(|(kind, bytes)| *kind == 41 && bytes.starts_with(&[1, 0]))
            {
                for p in [
                    at,
                    at.up(),
                    at.down(),
                    BlockPos::floored(pos.x, pos.y, pos.z),
                ] {
                    if let Ok((b, s)) = w.get_block_and_block_state(&p).await
                        && b.name.ends_with("campfire")
                    {
                        let next = crate::block::fixtures::state(&b, s.id, &[("lit", "false")]);
                        w.replace_block_state(&p, s.id, next, crate::world::BlockFlags::NOTIFY_ALL)
                            .await;
                    }
                }
            }
            self.entity.play_sound(Sound::EntitySplashPotionBreak).await;
            self.entity.remove().await;
            if self.stack.item.id == Item::LINGERING_POTION.id {
                let cloud = w.create_entity(pos, EntityType::AREA_EFFECT_CLOUD);
                w.spawn_entity(Arc::new(Bottle {
                    entity: cloud,
                    age: AtomicU32::new(0),
                    owner: self.owner,
                    stack: self.stack.clone(),
                    cloud: true,
                }))
                .await;
                return;
            }
            4.
        };
        let list = effects(&self.stack);
        for player in w.nearby_player_list(pos, radius).await.iter() {
            if player.gamemode.load() == GameMode::Spectator
                || player.living_entity.health.load() <= 0.0
            {
                continue;
            }
            let scale = if self.cloud {
                0.25
            } else {
                (1. - player.position().squared_distance_to_vec(pos).sqrt() / radius) as f32
            };
            for &(kind, time, amp) in &list {
                player.receive_effect(kind, time, amp, scale).await;
            }
        }
        let radius_sq = radius * radius;
        let targets: Vec<_> = {
            let entities = w.entities.read().await;
            entities
                .values()
                .filter_map(|mob| {
                    let living = mob.get_living_entity()?;
                    if living.health.load() <= 0. {
                        return None;
                    }
                    let dist_sq = living.entity.pos.load().squared_distance_to_vec(pos);
                    (dist_sq <= radius_sq).then(|| (dist_sq.sqrt(), mob.clone()))
                })
                .collect()
        };
        for (d, mob) in targets {
            let Some(living) = mob.get_living_entity() else {
                continue;
            };
            if living.health.load() <= 0. {
                continue;
            }
            let undead = matches!(
                living.entity.entity_type.resource_name,
                "zombie"
                    | "husk"
                    | "drowned"
                    | "skeleton"
                    | "stray"
                    | "wither_skeleton"
                    | "zombie_villager"
                    | "zombified_piglin"
            );
            for &(kind, time, amp) in &list {
                let scale = if self.cloud {
                    0.25
                } else {
                    (1. - d / radius) as f32
                };
                if matches!(kind, E::InstantHealth | E::InstantDamage) {
                    if (kind == E::InstantDamage) != undead {
                        if scale > 0.
                            && mob
                                .damage(
                                    6. * 2f32.powi(i32::from(amp.min(30))) * scale,
                                    DamageType::MAGIC,
                                )
                                .await
                            && self.owner >= 0
                            && let Some(owner) = w.get_player_by_id(self.owner).await
                        {
                            living.last_player_hit.store(Some(self.owner));
                            living.player_hit_ticks.store(100, Relaxed);
                            living.villager_hurt_by(owner.gameprofile.id).await;
                            living.looting.store(owner.held_looting().await, Relaxed);
                        }
                    } else if scale > 0. {
                        living
                            .set_health(
                                (living.health.load()
                                    + 4. * 2f32.powi(i32::from(amp.min(30))) * scale)
                                    .min(living.max_health()),
                            )
                            .await;
                    }
                } else {
                    living
                        .add_effect(Effect {
                            r#type: kind,
                            duration: if time == -1 {
                                -1
                            } else {
                                (time as f32 * scale) as i32
                            },
                            amplifier: amp,
                            ambient: false,
                            show_particles: true,
                            show_icon: true,
                        })
                        .await;
                }
            }
        }
    }
}

// PotionContents carries custom effects after the optional potion ID and color.
// Only the active instance in each hidden-effect chain applies on impact.
fn custom_potion_effects(mut data: &[u8]) -> Option<Vec<(E, i32, u8)>> {
    fn flag(data: &mut &[u8]) -> Option<bool> {
        let (&value, tail) = data.split_first()?;
        *data = tail;
        Some(value != 0)
    }
    if flag(&mut data)? {
        read_int(&mut data)?;
    }
    if flag(&mut data)? {
        data = data.get(4..)?;
    }
    let mut list = Vec::new();
    for _ in 0..read_int(&mut data)?.clamp(0, 64) {
        let id = usize::try_from(read_int(&mut data)?).ok()?;
        for depth in 0..16 {
            let amp = u8::try_from(read_int(&mut data)?).ok()?;
            let time = read_int(&mut data)?;
            data = data.get(3..)?;
            if depth == 0
                && let Some(effect) = STATUS_EFFECT_TYPES.get(id).copied().flatten()
            {
                list.push((effect, time, amp));
            }
            if !flag(&mut data)? {
                break;
            }
            if depth == 15 {
                return None;
            }
        }
    }
    Some(list)
}
fn append_potion_effects(bytes: &[u8], list: &mut Vec<(E, i32, u8)>) {
    let mut data = bytes;
    if let Some((&1, tail)) = data.split_first() {
        data = tail;
        if let Some(id) = read_int(&mut data).and_then(|v| u8::try_from(v).ok()) {
            list.extend(potion(id));
        }
    }
    if let Some(custom) = custom_potion_effects(bytes) {
        list.extend(custom);
    }
}

fn arrow_effects(stack: &ItemStack) -> Vec<(E, i32, u8)> {
    if stack.item.id == Item::SPECTRAL_ARROW.id {
        return vec![(E::Glowing, 200, 0)];
    }
    if stack.item.id != Item::TIPPED_ARROW.id {
        return vec![];
    }
    let mut list = Vec::new();
    if let Some((_, bytes)) = stack.patch.added.iter().find(|x| x.0 == 41) {
        append_potion_effects(bytes, &mut list);
    }
    for (_, time, _) in &mut list {
        if *time != -1 {
            *time = (*time / 8).max(1);
        }
    }
    list
}
pub(super) async fn arrow_player(stack: &ItemStack, p: &Player) {
    if p.living_entity.health.load() <= 0. {
        return;
    }
    for (kind, time, amp) in arrow_effects(stack) {
        p.receive_effect(kind, time, amp, 1.).await;
    }
}
pub(super) async fn arrow_mob(stack: &ItemStack, m: &dyn EntityBase, l: &LivingEntity) {
    if l.health.load() <= 0. {
        return;
    }
    let undead = super::enchanting::sensitive(l.entity.entity_type.resource_name, "smite");
    for (kind, time, amp) in arrow_effects(stack) {
        if matches!(kind, E::InstantDamage | E::InstantHealth) {
            if (kind == E::InstantDamage) != undead {
                m.damage((6u32 << amp.min(6)) as f32, DamageType::MAGIC)
                    .await;
            } else {
                l.set_health((l.health.load() + (4u32 << amp.min(6)) as f32).min(l.max_health()))
                    .await;
            }
        } else if !l
            .get_effect(kind)
            .await
            .is_some_and(|old| old.amplifier > amp || old.amplifier == amp && old.duration >= time)
        {
            l.add_effect(Effect {
                r#type: kind,
                duration: time,
                amplifier: amp,
                ambient: false,
                show_particles: true,
                show_icon: true,
            })
            .await;
        }
    }
}
