use super::{
    Entity, EntityBase, enchanting::level, item::ItemEntity, living::LivingEntity, player::Player,
};
use crate::server::Server;
use pumpkin_protocol::{
    codec::slot::Slot,
    ser::{deserializer::Deserializer, serializer::Serializer},
};
use serde::{Deserialize, Serialize};
fn arrow(stack: &ItemStack) -> bool {
    matches!(
        stack.item.registry_key,
        "arrow" | "spectral_arrow" | "tipped_arrow"
    )
}
fn crossbow_ammo(stack: &ItemStack) -> bool {
    arrow(stack) || stack.item.id == Item::FIREWORK_ROCKET.id
}

fn loaded(stack: &ItemStack) -> Option<Vec<ItemStack>> {
    let bytes = &stack.patch.added.iter().find(|x| x.0 == 39)?.1;
    let (&count, mut payload) = bytes.split_first()?;
    if !(1..=3).contains(&count) {
        return None;
    }
    let mut shots = Vec::with_capacity(count.into());
    for _ in 0..count {
        let ammo = Slot::deserialize(&mut Deserializer::new(&mut payload))
            .ok()?
            .to_stack()
            .ok()??;
        if ammo.item_count != 1 || !crossbow_ammo(&ammo) {
            return None;
        }
        shots.push(ammo);
    }
    payload.is_empty().then_some(shots)
}

use pumpkin_data::{damage::DamageType, entity::EntityType, item::Item, sound::Sound};
use pumpkin_protocol::client::play::{MetaDataType, Metadata};
use pumpkin_util::{
    GameMode,
    math::{position::BlockPos, vector3::Vector3},
};
use pumpkin_world::item::ItemStack;
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering::Relaxed},
};

pub struct Draw {
    slot: usize,
    stack: ItemStack,
    started: i32,
}
impl Player {
    pub async fn wear(&self, slot: usize, stack: &ItemStack) {
        self.damage_matching_slot(slot, 1, false, Some(stack)).await;
    }
    async fn ammo(
        &self,
        weapon: &ItemStack,
        slot: usize,
        consume: bool,
    ) -> Option<(ItemStack, bool)> {
        let creative = self.gamemode.load() == GameMode::Creative;
        let mut inv = self.inventory.lock().await;
        if inv.get_slot(slot).ok()?.as_ref() != Some(weapon) {
            return None;
        }
        let crossbow = weapon.item.id == Item::CROSSBOW.id;
        // Only held rockets qualify. Searching the rest of the inventory is arrow-only.
        let index = [
            pumpkin_inventory::player::SLOT_OFFHAND,
            inv.get_selected_slot(),
        ]
        .into_iter()
        .find(|&i| {
            inv.get_slot(i)
                .ok()
                .and_then(|s| s.as_ref())
                .is_some_and(|s| if crossbow { crossbow_ammo(s) } else { arrow(s) })
        })
        .or_else(|| inv.get_slot_filtered(&|s| s.is_some_and(arrow)));
        let mut ammo = if let Some(i) = index {
            inv.get_slot(i).ok()?.clone().filter(|s| s.item_count > 0)?
        } else if creative {
            ItemStack::new(1, Item::ARROW)
        } else {
            return None;
        };
        ammo.item_count = 1;
        if !consume {
            return Some((ammo, false));
        }
        if crossbow {
            let mut stack = weapon.clone();
            let count = if level(weapon, "multishot") > 0 { 3 } else { 1 };
            let mut bytes = vec![count];
            for _ in 0..count {
                Slot::from(&ammo)
                    .serialize(&mut Serializer::new(&mut bytes))
                    .ok()?;
            }
            stack.patch.added.retain(|v| v.0 != 39);
            stack.patch.removed.retain(|&id| id != 39);
            stack.patch.added.push((39, bytes));
            *inv.get_slot(slot).ok()? = Some(stack);
        }
        let free = creative
            || (!crossbow && ammo.item.id == Item::ARROW.id && level(weapon, "infinity") > 0);
        if !free {
            let source = inv.get_slot(index?).ok()?;
            let arrows = source.as_mut()?;
            arrows.item_count -= 1;
            if arrows.item_count == 0 {
                *source = None;
            }
        }
        drop(inv);
        if crossbow || !free {
            self.send_inventory().await;
        }
        Some((ammo, !free))
    }
    pub async fn draw(&self, slot: usize, mut stack: ItemStack) {
        let name = stack.item.registry_key;
        if name == "crossbow"
            && stack
                .patch
                .added
                .iter()
                .any(|v| v.0 == 39 && v.1.first().is_some_and(|n| *n > 0))
        {
            let Some(ammo) = loaded(&stack) else { return };
            let mut inv = self.inventory.lock().await;
            if inv.get_slot(slot).ok().and_then(|v| v.as_ref()) != Some(&stack) {
                return;
            }
            stack.patch.added.retain(|v| v.0 != 39);
            self.update_single_slot(&mut inv, slot, stack.clone()).await;
            drop(inv);
            let mut wear = 0;
            for (projectile, angle) in ammo.into_iter().zip([0., -10., 10.]) {
                let cost = if projectile.item.id == Item::FIREWORK_ROCKET.id {
                    3
                } else {
                    1
                };
                if self
                    .launch(stack.clone(), 1., angle, Some(projectile.clone()))
                    .await
                {
                    wear += cost;
                } else if angle == 0. && self.gamemode.load() != GameMode::Creative {
                    self.return_stack(projectile).await;
                }
            }
            if wear > 0 {
                self.damage_matching_slot(slot, wear, false, Some(&stack))
                    .await;
            }
            return;
        }
        if name != "trident" && self.ammo(&stack, slot, false).await.is_none() {
            return;
        }
        *self.draw.lock().await = Some(Draw {
            slot,
            stack,
            started: self.tick_counter.load(Relaxed),
        });
        self.hand_animation(if slot == 45 { 3 } else { 1 }).await;
    }
    pub async fn release_draw(&self) {
        let Some(Draw {
            slot,
            stack,
            started,
        }) = self.draw.lock().await.take()
        else {
            return;
        };
        self.hand_animation(0).await;
        let ticks = self.tick_counter.load(Relaxed).saturating_sub(started);
        if self
            .hand_stack(i32::from(slot == 45))
            .await
            .is_none_or(|(i, s)| i != slot || s != stack)
        {
            return;
        }
        match stack.item.registry_key {
            "crossbow" => {
                if ticks >= 25 - 5 * i32::from(level(&stack, "quick_charge")) {
                    self.ammo(&stack, slot, true).await;
                }
            }
            "trident" => {
                let damage = super::survival::get_item_damage(&stack);
                let limit = super::survival::durability_limit(&stack);
                let riptide = level(&stack, "riptide");
                if riptide > 0 {
                    if ticks < 10 || limit.is_some_and(|max| damage >= max - 1) {
                        return;
                    }
                    let world = self.world().await;
                    let e = &self.living_entity.entity;
                    let pos = e.block_pos.load();
                    let rain = world.weather.lock().await.raining;
                    if !world.get_block(&pos).await.is_ok_and(|b| b.name == "water")
                        && !(rain && exposed(&world, pos).await && world.rains_at(pos).await)
                    {
                        return;
                    }
                    let yaw = f64::from(e.yaw.load()).to_radians();
                    let pitch = f64::from(e.pitch.load()).to_radians();
                    let speed = 0.75 * (1. + f64::from(riptide));
                    self.survival
                        .start_spin(level(&stack, "impaling"), self.position());
                    self.hand_animation(4).await;
                    e.play_sound(match riptide {
                        1 => Sound::ItemTridentRiptide1,
                        2 => Sound::ItemTridentRiptide2,
                        _ => Sound::ItemTridentRiptide3,
                    })
                    .await;
                    let lift = if e.on_ground.load(Relaxed)
                        && world
                            .get_block_state(&pos.up().up())
                            .await
                            .is_ok_and(|s| s.collision_shapes.is_empty())
                    {
                        0.6
                    } else {
                        0.
                    };
                    let momentum = e.velocity.load();
                    e.set_velocity(momentum.add(&Vector3::new(
                        -yaw.sin() * pitch.cos() * speed,
                        -pitch.sin() * speed + lift,
                        yaw.cos() * pitch.cos() * speed,
                    )))
                    .await;
                    self.wear(slot, &stack).await;
                    return;
                }
                if ticks < 10 || limit.is_some_and(|max| damage >= max - 1) {
                    return;
                }
                let Some(paid) = self.debit_one(slot, &stack, None).await else {
                    return;
                };
                let mut thrown = stack.clone();
                if paid
                    && limit.is_some()
                    && rand::random::<u16>() % (u16::from(level(&thrown, "unbreaking")) + 1) == 0
                {
                    super::survival::set_item_damage(&mut thrown, damage + 1);
                }
                if !self.launch(thrown, 1., 0., None).await && paid {
                    self.refund_placement(slot, &stack).await;
                }
            }
            _ => {
                let t = ticks as f64 / 20.;
                let power = ((t * t + 2. * t) / 3.).min(1.);
                if power < 0.1 {
                    return;
                }
                let Some((ammo, paid_ammo)) = self.ammo(&stack, slot, true).await else {
                    return;
                };
                if self
                    .launch(stack.clone(), power, 0., Some(ammo.clone()))
                    .await
                {
                    self.wear(slot, &stack).await;
                } else if paid_ammo {
                    self.return_stack(ammo).await;
                }
            }
        }
    }
    pub async fn toss(&self, slot: usize, s: &ItemStack) {
        let fire = s.item.id == Item::FIRE_CHARGE.id;
        let pearl = s.item.id == Item::ENDER_PEARL.id;
        let snowball = s.item.id == Item::SNOWBALL.id;
        let wind = s.item.id == Item::WIND_CHARGE.id;
        let Some(paid) = self.debit_one(slot, s, None).await else {
            return;
        };
        let w = self.world().await;
        let e = &self.living_entity.entity;
        let yaw = f64::from(e.yaw.load()).to_radians();
        let pitch = f64::from(e.pitch.load()).to_radians();
        let speed = if fire { 1.15 } else { 1.5 };
        let v = Vector3::new(
            -yaw.sin() * pitch.cos() * speed,
            -pitch.sin() * speed,
            yaw.cos() * pitch.cos() * speed,
        );
        let proj_type = if fire {
            EntityType::SMALL_FIREBALL
        } else if pearl {
            EntityType::ENDER_PEARL
        } else if snowball {
            EntityType::SNOWBALL
        } else if wind {
            EntityType::WIND_CHARGE
        } else {
            EntityType::EGG
        };
        let entity = w.create_entity(
            self.position()
                .add_raw(0., if e.sneaking.load(Relaxed) { 1.17 } else { 1.52 }, 0.),
            proj_type,
        );
        entity.velocity.store(v);
        entity.spawn_data.store(self.entity_id(), Relaxed);
        let (yaw, pitch) = angles(v);
        entity.set_rotation(yaw, pitch);
        if !w
            .spawn_entity(Arc::new(Shot {
                entity,
                owner: self.entity_id(),
                player_owned: true,
                pickup: None,
                effects: Default::default(),
                damage: if fire {
                    5.
                } else if wind {
                    1.
                } else {
                    0.
                },
                age: AtomicU32::new(0),
            }))
            .await
        {
            if paid {
                self.refund_placement(slot, s).await;
            }
            return;
        }
        e.play_sound(if fire {
            Sound::EntityBlazeShoot
        } else if pearl {
            Sound::EntityEnderPearlThrow
        } else if snowball {
            Sound::EntitySnowballThrow
        } else if wind {
            Sound::EntityWindChargeThrow
        } else {
            Sound::EntityEggThrow
        })
        .await;
    }
    async fn launch(
        &self,
        stack: ItemStack,
        power: f64,
        angle: f64,
        ammo: Option<ItemStack>,
    ) -> bool {
        let world = self.world().await;
        let e = &self.living_entity.entity;
        let trident = stack.item.id == Item::TRIDENT.id;
        let crossbow = stack.item.id == Item::CROSSBOW.id;
        let pitch = f64::from(e.pitch.load()).to_radians();
        let yaw = (f64::from(e.yaw.load()) + angle).to_radians();
        let rocket = crossbow
            && ammo
                .as_ref()
                .is_some_and(|s| s.item.id == Item::FIREWORK_ROCKET.id);
        let speed = if rocket {
            1.6
        } else if trident {
            2.5
        } else if crossbow {
            3.15
        } else {
            power * 3.
        };
        let v = Vector3::new(
            -yaw.sin() * pitch.cos() * speed,
            -pitch.sin() * speed,
            yaw.cos() * pitch.cos() * speed,
        );
        let entity = world.create_entity(
            self.position().add_raw(0., 1.5, 0.),
            if rocket {
                EntityType::FIREWORK_ROCKET
            } else if trident {
                EntityType::TRIDENT
            } else if ammo
                .as_ref()
                .is_some_and(|s| s.item.id == Item::SPECTRAL_ARROW.id)
            {
                EntityType::SPECTRAL_ARROW
            } else {
                EntityType::ARROW
            },
        );
        entity.spawn_data.store(self.entity_id() + 1, Relaxed);
        let (yaw, pitch) = angles(v);
        entity.set_rotation(yaw, pitch);
        entity.velocity.store(v);
        if rocket && let Some(projectile) = &ammo {
            if !super::use_item::spawn_rocket(&world, entity, projectile, None, true).await {
                return false;
            }
            e.play_sound(Sound::ItemCrossbowShoot).await;
            return true;
        }
        let bonus = level(&stack, "power");
        let damage = if trident {
            8.
        } else {
            (speed
                * (2.
                    + if bonus > 0 {
                        0.5 + f64::from(bonus) * 0.5
                    } else {
                        0.
                    }))
            .ceil() as f32
        };
        let effects = ProjectileEffects {
            ammo: ammo.clone(),
            punch: level(&stack, "punch"),
            flame: level(&stack, "flame") > 0,
            piercing: level(&stack, "piercing"),
            impaling: level(&stack, "impaling"),
            channeling: level(&stack, "channeling") > 0,
            ..Default::default()
        };
        if effects.flame {
            entity.set_on_fire(true).await;
        }
        let pickup = if angle != 0.
            || self.gamemode.load() == GameMode::Creative
            || (!crossbow
                && level(&stack, "infinity") > 0
                && ammo.as_ref().is_some_and(|s| s.item.id == Item::ARROW.id))
        {
            None
        } else if trident {
            Some(stack)
        } else {
            ammo
        };
        if !world
            .spawn_entity(Arc::new(Shot {
                entity,
                owner: self.entity_id(),
                player_owned: true,
                pickup,
                effects,
                damage,
                age: AtomicU32::new(0),
            }))
            .await
        {
            return false;
        }
        if crossbow {
            self.advancement_event("shot_crossbow", "crossbow").await;
        }
        e.play_sound(if trident {
            Sound::ItemTridentThrow
        } else if crossbow {
            Sound::ItemCrossbowShoot
        } else {
            Sound::EntityArrowShoot
        })
        .await;
        true
    }
}
// AbstractArrow uses positive pitch above the horizon and yaw measured toward +X.
/// None delegates to ordinary dispensing. Some(false) returns the reserved ammunition.
pub(crate) async fn dispense(
    w: &Arc<crate::world::World>,
    at: BlockPos,
    dir: pumpkin_world::block::BlockDirection,
    s: &ItemStack,
) -> Option<bool> {
    let (kind, damage, speed) = match s.item.registry_key {
        "arrow" | "tipped_arrow" => (EntityType::ARROW, 3., 1.1),
        "spectral_arrow" => (EntityType::SPECTRAL_ARROW, 3., 1.1),
        "egg" => (EntityType::EGG, 0., 1.1),
        "snowball" => (EntityType::SNOWBALL, 0., 1.1),
        "wind_charge" => (EntityType::WIND_CHARGE, 1., 1.5),
        "fire_charge" => (EntityType::SMALL_FIREBALL, 5., 1.),
        "experience_bottle" => (EntityType::EXPERIENCE_BOTTLE, 0., 1.375),
        "firework_rocket" => (EntityType::FIREWORK_ROCKET, 0., 0.5),
        "splash_potion" | "lingering_potion" => (EntityType::POTION, 0., 1.375),
        _ => return None,
    };
    let d = dir.to_offset().to_f64();
    let origin = at
        .to_f64()
        .add_raw(0., 0.5, 0.)
        .add(&d.multiply(0.7, 0.7, 0.7));
    let entity = w.create_entity(origin, kind);
    let (rise, spread) = match kind {
        EntityType::FIREWORK_ROCKET | EntityType::WIND_CHARGE => (0., 0.),
        EntityType::SMALL_FIREBALL => (0., 0.11485),
        EntityType::POTION | EntityType::EXPERIENCE_BOTTLE => (0.1, 0.0172275 * 3.),
        _ => (0.1, 0.0172275 * 6.),
    };
    let aim = d.add_raw(0., rise, 0.);
    let factor = 1. / aim.length();
    let noise = || (rand::random::<f64>() - rand::random::<f64>()) * spread;
    let v = aim
        .multiply(factor, factor, factor)
        .add_raw(noise(), noise(), noise())
        .multiply(speed, speed, speed);
    entity.velocity.store(v);
    let (yaw, pitch) = angles(v);
    entity.set_rotation(yaw, pitch);
    let admitted = if kind == EntityType::FIREWORK_ROCKET {
        super::use_item::spawn_rocket(w, entity, s, None, true).await
    } else if matches!(kind, EntityType::POTION | EntityType::EXPERIENCE_BOTTLE) {
        super::potions::launch_bottle(w, entity, -1, s.clone()).await
    } else {
        let ammo = arrow(s).then(|| s.clone());
        let effects = ProjectileEffects {
            ammo: ammo.clone(),
            flame: kind == EntityType::SMALL_FIREBALL,
            ..Default::default()
        };
        w.spawn_entity(Arc::new(Shot {
            entity,
            owner: -1,
            player_owned: false,
            pickup: ammo,
            effects,
            damage,
            age: AtomicU32::new(0),
        }))
        .await
    };
    if !admitted {
        return Some(false);
    }
    w.play_block_sound(
        Sound::BlockDispenserLaunch,
        pumpkin_data::sound::SoundCategory::Blocks,
        at,
    )
    .await;
    Some(true)
}
fn angles(v: Vector3<f64>) -> (f32, f32) {
    (
        v.x.atan2(v.z).to_degrees() as f32,
        v.y.atan2(v.x.hypot(v.z)).to_degrees() as f32,
    )
}
async fn exposed(w: &crate::world::World, p: BlockPos) -> bool {
    w.loaded_top_block(pumpkin_util::math::vector2::Vector2::new(p.0.x, p.0.z))
        .await
        .is_some_and(|top| top <= p.0.y)
}
#[derive(Default)]
pub(super) struct ProjectileEffects {
    ammo: Option<ItemStack>,
    punch: u8,
    flame: bool,
    piercing: u8,
    impaling: u8,
    channeling: bool,
    hits: std::sync::Mutex<Vec<i32>>,
}
impl ProjectileEffects {
    fn fresh(&self, id: i32) -> bool {
        !self.hits.lock().unwrap().contains(&id)
    }
    fn stops(&self, id: i32) -> bool {
        let mut hits = self.hits.lock().unwrap();
        hits.push(id);
        hits.len() > usize::from(self.piercing)
    }
    async fn punch(&self, e: &Entity, v: Vector3<f64>) {
        if self.punch > 0 {
            let factor = 0.6 * f64::from(self.punch) / v.x.hypot(v.z).max(0.001);
            e.set_velocity(e.velocity.load().add_raw(v.x * factor, 0.1, v.z * factor))
                .await;
        }
    }
    async fn channel(&self, w: &Arc<crate::world::World>, pos: Vector3<f64>) {
        let block_pos = BlockPos::floored(pos.x, pos.y, pos.z);
        if !self.channeling
            || !w.weather.lock().await.thundering
            || !exposed(w, block_pos).await
            || !w.rains_at(block_pos).await
        {
            return;
        }
        strike(w, pos, false).await;
    }
}
pub(crate) async fn strike(w: &Arc<crate::world::World>, pos: Vector3<f64>, natural: bool) {
    let at = BlockPos::floored(pos.x, pos.y, pos.z);
    let rod_support = w.strike_ground(at).await;
    crate::block::structures::clean_copper(w, at, rod_support).await;
    let bolt = w.create_entity(pos, EntityType::LIGHTNING_BOLT);
    w.broadcast_packet_all(&bolt.create_spawn_packet()).await;
    w.play_sound(
        Sound::EntityLightningBoltThunder,
        pumpkin_data::sound::SoundCategory::Weather,
        &pos,
    )
    .await;
    let targets: Vec<_> = w
        .entities
        .read()
        .await
        .values()
        .filter(|e| {
            e.get_living_entity().is_some()
                && e.get_entity().pos.load().squared_distance_to_vec(pos) < 9.
        })
        .cloned()
        .collect();
    for target in targets {
        if let Some(m) = target.mob()
            && m.struck(w).await
        {
            continue;
        }
        target.damage(5., DamageType::LIGHTNING_BOLT).await;
        if let Some(l) = target.get_living_entity() {
            l.ignite_mob(160).await;
        }
    }
    if natural
        || pumpkin_config::advanced_config().pvp.enabled
            && w.gamerules.read().unwrap_or_else(|e| e.into_inner()).pvp
    {
        for player in w.nearby_player_list(pos, 3.).await {
            if matches!(
                player.gamemode.load(),
                GameMode::Survival | GameMode::Adventure
            ) {
                player.damage(5., DamageType::LIGHTNING_BOLT).await;
                player.survival.fire_ticks.fetch_max(160, Relaxed);
            }
        }
    }
    let world = Arc::downgrade(w);
    let id = bolt.entity_id;
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        if let Some(w) = world.upgrade() {
            w.broadcast_packet_all(&pumpkin_protocol::client::play::CRemoveEntities::new(&[
                id.into()
            ]))
            .await;
        }
    });
}
pub(super) struct Shot {
    pub(super) effects: ProjectileEffects,
    pub(super) entity: Entity,
    pub(super) owner: i32,
    pub(super) player_owned: bool,
    pub(super) pickup: Option<ItemStack>,
    pub(super) damage: f32,
    pub(super) age: AtomicU32,
}
impl Shot {
    // Expiration and leaving the world are not impacts. Only Loyalty returns an item.
    async fn despawn(&self, world: &crate::world::World) {
        self.entity.remove().await;
        if let Some(stack) = &self.pickup
            && stack.item.id == Item::TRIDENT.id
            && level(stack, "loyalty") > 0
            && let Some(owner) = world.get_player_by_id(self.owner).await
        {
            owner.return_stack(stack.clone()).await;
        }
    }
}

#[async_trait::async_trait]
impl EntityBase for Shot {
    fn get_entity(&self) -> &Entity {
        &self.entity
    }
    fn get_living_entity(&self) -> Option<&LivingEntity> {
        None
    }
    async fn damage(&self, _a: f32, _d: DamageType) -> bool {
        false
    }
    async fn tick(&self, server: &Server) {
        let w = self.entity.world.read().await.clone();
        let mut pos = self.entity.pos.load();
        let v = self.entity.velocity.load();
        let age = self.age.fetch_add(1, Relaxed);
        let expired = if matches!(
            self.entity.entity_type,
            EntityType::ARROW | EntityType::SPECTRAL_ARROW
        ) {
            age >= pumpkin_config::advanced_config()
                .performance
                .arrow_despawn_rate
        } else if self.entity.entity_type == EntityType::TRIDENT {
            age >= pumpkin_config::advanced_config()
                .performance
                .trident_despawn_rate
        } else {
            age > 160
        };
        let dead_owner = self.entity.entity_type == EntityType::ENDER_PEARL
            && w.gamerules
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .ender_pearls_vanish_on_death
            && w.get_player_by_id(self.owner)
                .await
                .is_some_and(|p| p.living_entity.health.load() <= 0.0);
        if expired || dead_owner {
            self.despawn(&w).await;
            return;
        }
        let mobs: Vec<_> = w
            .entities
            .read()
            .await
            .values()
            .filter(|e| {
                e.get_entity().entity_id != self.owner
                    && e.get_living_entity()
                        .is_some_and(|living| living.health.load() > 0.)
                    && e.get_entity().pos.load().squared_distance_to_vec(pos) < 64.
            })
            .cloned()
            .collect();
        let players = w.nearby_player_list(pos, 6.).await;
        let fire = matches!(
            self.entity.entity_type,
            EntityType::SMALL_FIREBALL
                | EntityType::FIREBALL
                | EntityType::WITHER_SKULL
                | EntityType::DRAGON_FIREBALL
                | EntityType::WIND_CHARGE
        );
        let egg = matches!(
            self.entity.entity_type,
            EntityType::EGG | EntityType::SNOWBALL | EntityType::ENDER_PEARL
        );
        let kind = if self.entity.entity_type == EntityType::WIND_CHARGE {
            DamageType::THROWN
        } else if fire {
            DamageType::FIREBALL
        } else if egg {
            DamageType::THROWN
        } else if self.entity.entity_type == EntityType::TRIDENT {
            DamageType::TRIDENT
        } else {
            DamageType::ARROW
        };
        let steps = (v.length() * 5.).ceil().max(1.) as usize;
        let d = 1. / steps as f64;
        let mut hit = false;
        let mut stop = false;
        let player_owned = self.player_owned;
        let can_hit_players = if player_owned {
            pumpkin_config::advanced_config().pvp.enabled
                && w.gamerules.read().unwrap_or_else(|e| e.into_inner()).pvp
        } else {
            true
        };
        for _ in 0..steps {
            let next = pos.add(&v.multiply(d, d, d));
            let Some(state) = crate::entity::ai::path::loaded_state(
                &w,
                BlockPos::floored(next.x, next.y, next.z),
            )
            .await
            .and_then(|id| w.get_state_by_id(id).ok()) else {
                self.despawn(&w).await;
                return;
            };
            if !state.collision_shapes.is_empty() {
                if pumpkin_data::block::Block::from_state_id(state.id)
                    .is_some_and(|b| b.name == "decorated_pot")
                    && {
                        let rules = w.gamerules.read().unwrap_or_else(|e| e.into_inner());
                        rules.projectiles_can_break_blocks && (player_owned || rules.mob_griefing)
                    }
                {
                    w.break_if_unchanged(
                        &BlockPos::floored(next.x, next.y, next.z),
                        None,
                        crate::world::BlockFlags::NOTIFY_ALL,
                        Some(state.id),
                    )
                    .await;
                }
                let at = BlockPos::floored(next.x, next.y, next.z);
                if (self.effects.flame || self.effects.channeling)
                    && let Ok(b) = w.get_block(&at).await
                {
                    match b.name {
                        "lightning_rod" => self.effects.channel(&w, next.add_raw(0., 1., 0.)).await,
                        "tnt" if self.effects.flame => {
                            crate::block::blocks::tnt::TNTBlock::prime(&w, &at).await;
                        }
                        "campfire" | "soul_campfire"
                            if self.effects.flame
                                && crate::block::fixtures::prop(&b, state.id, "waterlogged")
                                    != "true" =>
                        {
                            let id =
                                crate::block::fixtures::state(&b, state.id, &[("lit", "true")]);
                            w.replace_block_state(
                                &at,
                                state.id,
                                id,
                                crate::world::BlockFlags::NOTIFY_ALL,
                            )
                            .await;
                        }
                        _ => {}
                    }
                }

                stop = true;
                break;
            }
            pos = next;
            if let Some(target) = mobs.iter().find(|e| {
                self.effects.fresh(e.get_entity().entity_id)
                    && e.get_entity().bounding_box.load().squared_magnitude(pos) < 0.04
            }) {
                let e = target.get_entity();
                let bonus = super::enchanting::impaling_bonus(
                    e.entity_type.resource_name,
                    self.effects.impaling,
                );
                let damage = if self.entity.entity_type == EntityType::SNOWBALL
                    && e.entity_type == EntityType::BLAZE
                {
                    3.
                } else {
                    self.damage + bonus
                };
                if self.effects.flame
                    && e.entity_type == EntityType::TNT_MINECART
                    && let Some(cart) = target.mob()
                {
                    cart.prime_cart(0).await;
                    stop = true;
                    break;
                }
                if target.damage(damage, kind).await {
                    if let Some(l) = target.get_living_entity() {
                        if let Some(ammo) = &self.effects.ammo {
                            super::potions::arrow_mob(ammo, target.as_ref(), l).await;
                        }
                        if player_owned {
                            l.last_player_hit.store(Some(self.owner));
                            l.player_hit_ticks.store(100, Relaxed);
                            let looting = if let Some(owner) = w.get_player_by_id(self.owner).await
                            {
                                if self.entity.entity_type == EntityType::TRIDENT {
                                    owner
                                        .advancement_event("player_hurt_entity", "trident")
                                        .await;
                                } else if matches!(
                                    self.entity.entity_type.resource_name,
                                    "arrow" | "spectral_arrow"
                                ) {
                                    owner.advancement_event("player_hurt_entity", "arrow").await;
                                }
                                l.villager_hurt_by(owner.gameprofile.id).await;
                                owner.held_looting().await
                            } else {
                                0
                            };
                            l.looting.store(looting, Relaxed);
                        }
                        if self.effects.flame {
                            l.ignite_mob(100).await;
                        }
                    }
                    self.effects.punch(e, v).await;
                }
                self.effects.channel(&w, pos).await;
                if !self.effects.stops(e.entity_id) {
                    continue;
                }
                hit = true;
                break;
            }
            if can_hit_players
                && let Some(target) = players.iter().find(|p| {
                    p.entity_id() != self.owner
                        && p.living_entity.health.load() > 0.
                        && self.effects.fresh(p.entity_id())
                        && matches!(p.gamemode.load(), GameMode::Survival | GameMode::Adventure)
                        && p.living_entity
                            .entity
                            .bounding_box
                            .load()
                            .squared_magnitude(pos)
                            < 0.04
                })
            {
                if target
                    .take_hit(
                        self.damage,
                        kind,
                        self.effects.piercing > 0,
                        Some(target.position().sub(&v)),
                    )
                    .await
                {
                    if let Some(ammo) = &self.effects.ammo {
                        super::potions::arrow_player(ammo, target).await;
                    }
                    if self.effects.flame {
                        target.survival.fire_ticks.fetch_max(100, Relaxed);
                    }
                    self.effects.punch(&target.living_entity.entity, v).await;
                    if player_owned {
                        if let Some(owner) = w.get_player_by_id(self.owner).await {
                            target.thorns(owner.as_ref()).await;
                        }
                    } else if let Some(owner) = w.get_entity_by_id(self.owner).await {
                        target.thorns(owner.as_ref()).await;
                    }
                }
                self.effects.channel(&w, pos).await;
                if !self.effects.stops(target.entity_id()) {
                    continue;
                }
                hit = true;
                break;
            }
        }
        if hit || stop {
            if self.entity.entity_type == EntityType::WIND_CHARGE {
                w.play_sound(
                    Sound::EntityWindChargeWindBurst,
                    pumpkin_data::sound::SoundCategory::Neutral,
                    &pos,
                )
                .await;
                for p in w.nearby_player_list(pos, 3.5).await {
                    if p.gamemode.load() == GameMode::Spectator
                        || (!can_hit_players && p.entity_id() != self.owner)
                    {
                        continue;
                    }
                    let pe = &p.living_entity.entity;
                    let delta = p.position().add_raw(0.0, 0.5, 0.0).sub(&pos);
                    let dist = delta.length().max(0.2);
                    let scale = (1.0 - (dist / 3.8)).max(0.25);
                    let vel = Vector3::new(
                        delta.x / dist * 0.85 * scale,
                        (delta.y / dist * 0.65 + 0.75) * scale,
                        delta.z / dist * 0.85 * scale,
                    );
                    if p.entity_id() == self.owner {
                        p.living_entity.fall_distance.store(0.0);
                    }
                    pe.set_velocity(vel).await;
                }
                for m in &mobs {
                    let me = m.get_entity();
                    let delta = me.pos.load().add_raw(0.0, 0.5, 0.0).sub(&pos);
                    let dist = delta.length();
                    if dist <= 3.5 {
                        let d = dist.max(0.2);
                        let scale = (1.0 - (d / 3.8)).max(0.25);
                        me.set_velocity(Vector3::new(
                            delta.x / d * 0.85 * scale,
                            (delta.y / d * 0.65 + 0.65) * scale,
                            delta.z / d * 0.85 * scale,
                        ))
                        .await;
                    }
                }
            } else if self.entity.entity_type == EntityType::ENDER_PEARL {
                if let Some(owner) = w.get_player_by_id(self.owner).await
                    && owner.gamemode.load() != GameMode::Spectator
                    && owner.living_entity.health.load() > 0.0
                {
                    let oe = &owner.living_entity.entity;
                    owner.living_entity.fall_distance.store(0.0);
                    owner
                        .clone()
                        .request_teleport(pos, oe.yaw.load(), oe.pitch.load())
                        .await;
                    crate::world::chunker::update_position(&owner).await;
                    w.play_sound(
                        Sound::EntityPlayerTeleport,
                        pumpkin_data::sound::SoundCategory::Players,
                        &pos,
                    )
                    .await;
                    if matches!(
                        owner.gamemode.load(),
                        GameMode::Survival | GameMode::Adventure
                    ) {
                        let pearl_dmg = pumpkin_config::advanced_config()
                            .gameplay
                            .ender_pearl_damage;
                        if pearl_dmg > 0.0 {
                            owner.damage(pearl_dmg, DamageType::ENDER_PEARL).await;
                        }
                    }
                    if rand::random::<u8>() % 20 == 0 {
                        let mite = super::mob::from_type(EntityType::ENDERMITE, pos, &w).await;
                        w.spawn_entity(mite).await;
                    }
                }
            } else if self.entity.entity_type == EntityType::EGG {
                w.send_entity_status(
                    &self.entity,
                    pumpkin_data::entity::EntityStatus::PlayDeathSoundOrAddProjectileHitParticles,
                )
                .await;
                if rand::random::<u8>() % 8 == 0 {
                    for _ in 0..if rand::random::<u8>() % 32 == 0 { 4 } else { 1 } {
                        let chicken = super::mob::from_type(EntityType::CHICKEN, pos, &w).await;
                        if let Some(m) = chicken.mob() {
                            m.animal.lock().await.age = -24000;
                        }
                        w.spawn_entity(chicken.clone()).await;
                        chicken
                            .get_entity()
                            .send_meta_data(&[Metadata::new(16, MetaDataType::Boolean, true)])
                            .await;
                    }
                }
            }
            let grief = pumpkin_config::advanced_config()
                .mob_ai
                .boss_and_ghast_griefing
                && w.gamerules
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .mob_griefing;
            if self.entity.entity_type == EntityType::FIREBALL {
                w.entity_explosion(server, self.entity.entity_id, pos, 1.0, true, grief, false)
                    .await;
            } else if self.entity.entity_type == EntityType::WITHER_SKULL
                && w.entity_explosion(server, self.entity.entity_id, pos, 1.0, true, grief, false)
                    .await
            {
                for p in w.nearby_player_list(pos, 3.0).await {
                    if p.gamemode.load() == GameMode::Spectator
                        || p.living_entity.health.load() <= 0.0
                    {
                        continue;
                    }
                    p.receive_effect(pumpkin_data::entity::EffectType::Wither, 200, 1, 1.0)
                        .await;
                }
            } else if self.entity.entity_type == EntityType::DRAGON_FIREBALL {
                for p in w.nearby_player_list(pos, 4.0).await {
                    p.damage(6.0, DamageType::DRAGON_BREATH).await;
                }
            }
            if self.entity.entity_type == EntityType::SMALL_FIREBALL
                && !hit
                && (self.owner == -1
                    || w.get_player_by_id(self.owner).await.is_some_and(|p| {
                        matches!(p.gamemode.load(), GameMode::Survival | GameMode::Creative)
                    }))
            {
                let at = BlockPos::floored(pos.x, pos.y, pos.z);
                if w.get_block_state(&at).await.is_ok_and(|s| s.air)
                    && w.get_block_state(&at.down())
                        .await
                        .is_ok_and(|s| !s.collision_shapes.is_empty())
                {
                    w.set_block_state(
                        &at,
                        pumpkin_data::block::Block::FIRE.default_state_id,
                        crate::world::BlockFlags::NOTIFY_ALL,
                    )
                    .await;
                }
            }
            self.entity.remove().await;
            if let Some(stack) = self.pickup.clone()
                && (!hit || stack.item.id == Item::TRIDENT.id)
            {
                if level(&stack, "loyalty") > 0
                    && let Some(owner) = w.get_player_by_id(self.owner).await
                {
                    owner.return_stack(stack).await;
                    return;
                }
                let item = Arc::new(
                    ItemEntity::from_stack(w.create_entity(pos, EntityType::ITEM), stack).await,
                );
                w.spawn_entity(item.clone()).await;
                item.send_meta_packet().await;
            }
        } else {
            self.entity.velocity.store(if fire {
                v
            } else {
                v.multiply(0.99, 0.99, 0.99)
                    .add_raw(0., if egg { -0.03 } else { -0.05 }, 0.)
            });
            let velocity = self.entity.velocity.load();
            let (yaw, pitch) = angles(velocity);
            self.entity.sync_motion(pos, velocity, yaw, pitch).await;
        }
    }
}
