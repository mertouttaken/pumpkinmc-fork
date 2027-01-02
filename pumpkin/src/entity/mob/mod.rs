use std::sync::Arc;

use super::ai::goal::target_goal::TargetGoal;
use async_trait::async_trait;
use pumpkin_data::entity::EntityType;
use pumpkin_util::math::vector3::Vector3;
use tokio::sync::Mutex;

use crate::{server::Server, world::World};

use super::{
    Entity, EntityBase,
    ai::{goal::Goal, path::Navigator},
    living::LivingEntity,
};

mod drops;
mod phantom;
mod tadpole;
pub(super) use tadpole::TADPOLE_TICKS;
pub(crate) mod spawn_data;
pub(crate) mod trades;
pub mod villager;
pub mod zombie;

/// Only ground mobs use the walking solver. Flying and aquatic species need their own physics.
pub(crate) fn walks(kind: EntityType) -> bool {
    kind.max_health.is_some()
        && !matches!(
            kind.resource_name,
            "allay"
                | "axolotl"
                | "bat"
                | "bee"
                | "blaze"
                | "breeze"
                | "cod"
                | "dolphin"
                | "elder_guardian"
                | "ender_dragon"
                | "ghast"
                | "glow_squid"
                | "guardian"
                | "parrot"
                | "pufferfish"
                | "salmon"
                | "shulker"
                | "squid"
                | "tadpole"
                | "tropical_fish"
                | "vex"
                | "wither"
                | "player"
        )
}

#[test]
fn ground_physics_excludes_fliers_fish_and_players() {
    for kind in [
        EntityType::ZOMBIE,
        EntityType::COW,
        EntityType::SKELETON,
        EntityType::PIG,
    ] {
        assert!(walks(kind));
    }
    for kind in [EntityType::BAT, EntityType::COD, EntityType::PLAYER] {
        assert!(!walks(kind));
    }
}

pub struct MobEntity {
    // Natural gear is rolled once, separately from items entrusted by players.
    pub(crate) natural_gear: Vec<(
        pumpkin_protocol::client::play::EquipmentSlot,
        pumpkin_world::item::ItemStack,
    )>,
    pub(crate) regional_difficulty: f32,
    pub(crate) special: super::special::Special,
    pub(crate) fuse: std::sync::atomic::AtomicU8,
    effect_ticks: std::sync::atomic::AtomicU32,
    pub(crate) from_spawner: std::sync::atomic::AtomicBool,
    pub(crate) has_riders: std::sync::atomic::AtomicBool,
    pub shell: super::shulker::Shell,
    pub ride: Mutex<super::riding::Ride>,
    pub animal: Mutex<super::animals::Animal>,
    pub living_entity: LivingEntity,
    pub goals: Mutex<Vec<(Arc<dyn Goal>, bool)>>,
    pub navigator: Mutex<Navigator>,
}

#[async_trait]
impl EntityBase for MobEntity {
    fn mob(&self) -> Option<&MobEntity> {
        Some(self)
    }
    async fn tick(&self, server: &Server) {
        if self.living_entity.entity.entity_type == EntityType::END_CRYSTAL {
            self.crystal_tick(server).await;
            return;
        }
        if super::animals::frame(self.living_entity.entity.entity_type.resource_name) {
            let e = &self.living_entity.entity;
            let w = e.world.read().await.clone();
            let face = pumpkin_world::block::BlockDirection::try_from(e.spawn_data.load(Relaxed))
                .unwrap_or(pumpkin_world::block::BlockDirection::North);
            let at = e.block_pos.load().offset(face.opposite().to_offset());
            let detached = if e.entity_type.resource_name == "painting" {
                !super::animals::painting_supported(&w, self, face).await
            } else {
                w.get_block_state(&at)
                    .await
                    .is_ok_and(|s| s.collision_shapes.is_empty())
            };
            if detached {
                let mut a = self.animal.lock().await;
                if self.living_entity.health.swap(0.) > 0. {
                    e.remove().await;
                    if let Some(s) = a.gear[0].take() {
                        crate::block::drop_stack(&w, &at, s).await;
                    }
                    if let Some(item) =
                        pumpkin_data::item::Item::from_registry_key(e.entity_type.resource_name)
                    {
                        crate::block::drop_stack(
                            &w,
                            &at,
                            pumpkin_world::item::ItemStack::new(1, item),
                        )
                        .await;
                    }
                }
            }
            return;
        }
        let living = &self.living_entity;
        if living.health.load() > 0.
            && let Ok(left) = living.burning.try_update(
                std::sync::atomic::Ordering::Relaxed,
                std::sync::atomic::Ordering::Relaxed,
                |x| x.checked_sub(1),
            )
        {
            let w = living.entity.world.read().await.clone();
            if w.get_block(&living.entity.block_pos.load())
                .await
                .is_ok_and(|b| b.name == "water")
            {
                living
                    .burning
                    .store(0, std::sync::atomic::Ordering::Relaxed);
                living.entity.set_on_fire(false).await;
            } else {
                if left % 20 == 0 {
                    self.damage(1., pumpkin_data::damage::DamageType::ON_FIRE)
                        .await;
                }
                if left == 1 {
                    living.entity.set_on_fire(false).await;
                }
            }
        }
        self.living_entity.tick(server).await;
        use std::sync::atomic::Ordering::Relaxed;
        if living.health.load() <= 0.0 {
            // LivingEntity increments death_time once per tick until removal.
            if living.death_time.load(Relaxed) == 1 {
                living.death_effects().await;
                if matches!(
                    living.entity.entity_type,
                    EntityType::ENDER_DRAGON | EntityType::WITHER
                ) {
                    let world = living.entity.world.read().await.clone();
                    if living.entity.entity_type == EntityType::ENDER_DRAGON {
                        world.dragon_exit().await;
                    }
                    let bar_id = living.entity.entity_uuid;
                    let players: Vec<_> = world.players.read().await.values().cloned().collect();
                    for pl in players {
                        pl.remove_bossbar(bar_id).await;
                    }
                }
                living.entity.release_leash(None).await;
                if super::riding::vehicle(living.entity.entity_type.resource_name)
                    || super::animals::horse(living.entity.entity_type.resource_name)
                    || super::animals::llama(living.entity.entity_type.resource_name)
                    || super::animals::steerable(living.entity.entity_type.resource_name)
                {
                    self.end_ride().await;
                }
                let mut a = self.animal.lock().await;
                let world = living.entity.world.read().await.clone();
                let pos = living.entity.block_pos.load();
                for stack in a.gear.iter_mut().filter_map(Option::take) {
                    if super::enchanting::level(&stack, "vanishing_curse") == 0 {
                        crate::block::drop_stack(&world, &pos, stack).await;
                    }
                }
                let baby = a.age < 0;
                let sheared = a.sheared > 0;
                drop(a);
                if matches!(
                    living.entity.entity_type.resource_name,
                    "villager" | "wandering_trader"
                ) {
                    world
                        .villager_trades
                        .lock()
                        .await
                        .forget_villager(living.entity.entity_uuid);
                }
                if baby {
                    return;
                }
                if living.entity.entity_type == EntityType::ARMOR_STAND {
                    crate::block::drop_stack(
                        &world,
                        &pos,
                        pumpkin_world::item::ItemStack::new(
                            1,
                            pumpkin_data::item::Item::ARMOR_STAND,
                        ),
                    )
                    .await;
                    return;
                }
                let surviving_gear: Vec<_> = {
                    let animal = self.animal.lock().await;
                    self.natural_gear
                        .iter()
                        .filter_map(|(slot, stack)| {
                            if let Some(idx) = armor_slot_index(*slot) {
                                if (animal.natural_broken & (1 << idx)) != 0 {
                                    return None;
                                }
                                let wear = animal.natural_wear[idx];
                                if wear > 0 {
                                    let mut worn = stack.clone();
                                    let cur = super::survival::get_item_damage(&worn);
                                    super::survival::set_item_damage(&mut worn, cur.max(wear));
                                    return Some((*slot, worn));
                                }
                            }
                            Some((*slot, stack.clone()))
                        })
                        .collect()
                };
                if living.player_hit_ticks.load(Relaxed) > 0
                    && let Some(id) = living.last_player_hit.load()
                    && let Some(player) = living
                        .entity
                        .world
                        .read()
                        .await
                        .clone()
                        .get_player_by_id(id)
                        .await
                {
                    if crate::net::progression::has_catalog() {
                        player
                            .advancement_event(
                                "player_killed_entity",
                                living.entity.entity_type.resource_name,
                            )
                            .await;
                    } else {
                        player
                            .grant_advancement("minecraft:adventure/root", "event")
                            .await;
                        if crate::block::spawner::hostile(living.entity.entity_type.resource_name) {
                            player
                                .grant_advancement("minecraft:adventure/kill_a_mob", "event")
                                .await;
                        }
                    }
                    world.record_raider_death(
                        living.entity.entity_uuid,
                        Some(player.gameprofile.id),
                    );
                    player
                        .increment_stat(
                            crate::net::progression::STAT_KILLED,
                            i32::from(living.entity.entity_type.id),
                            1,
                        )
                        .await;
                } else {
                    world.record_raider_death(living.entity.entity_uuid, None);
                }
                drops::spawn(
                    &living.entity,
                    living.player_hit_ticks.load(Relaxed) > 0,
                    living.looting.load(Relaxed),
                    living.burning.load(Relaxed) > 0,
                    &surviving_gear,
                    self.from_spawner.load(Relaxed),
                    sheared,
                )
                .await;
            }
            return;
        }
        if living.has_effects.load(Relaxed) {
            let mut effects = living.active_effects.lock().await;
            let previous_count = effects.len();
            let mut change = 0.;
            let tick = self.effect_ticks.fetch_add(1, Relaxed).wrapping_add(1);
            effects.retain(|kind, e| {
                use pumpkin_data::entity::EffectType::*;
                let clock = if e.duration == -1 {
                    tick
                } else {
                    e.duration as u32
                };
                match kind {
                    Poison
                        if clock % (25 >> e.amplifier.min(4)) == 0 && living.health.load() > 1. =>
                    {
                        change -= 1.
                    }
                    Regeneration if clock % (50 >> e.amplifier.min(5)) == 0 => change += 1.,
                    _ => {}
                }
                if e.duration > 0 {
                    e.duration -= 1;
                }
                e.duration != 0
            });
            let lost_boost = !effects.contains_key(&pumpkin_data::entity::EffectType::HealthBoost)
                && living.health_bonus.load() > 0.;
            if lost_boost {
                living.health_bonus.store(0.);
            }
            living.has_effects.store(!effects.is_empty(), Relaxed);
            let expired = previous_count != effects.len();
            drop(effects);
            if expired {
                living.sync_effect_flags().await;
            }
            if lost_boost {
                living.sync_max_health().await;
            }
            if change != 0. || (lost_boost && living.health.load() > living.max_health()) {
                living
                    .set_health((living.health.load() + change).clamp(1., living.max_health()))
                    .await;
            }
        }
        if living
            .player_hit_ticks
            .try_update(Relaxed, Relaxed, |n| n.checked_sub(1))
            == Ok(1)
        {
            living.last_player_hit.store(None);
            living.looting.store(0, Relaxed);
        }
        if living.entity.entity_type == EntityType::TADPOLE && self.tadpole_tick().await {
            return;
        }
        if living.entity.item_traits.get().is_some_and(|d| d.no_ai) {
            self.animal_tick().await;
            if walks(living.entity.entity_type) {
                self.navigator
                    .lock()
                    .await
                    .move_body(&living.entity, 0.08, false)
                    .await;
            }
            return;
        }
        if living.entity.entity_type == EntityType::PHANTOM {
            self.phantom_tick().await;
            return;
        }
        if living.entity.entity_type == EntityType::SHULKER {
            self.shulker_tick().await;
            return;
        }
        if matches!(
            living.entity.entity_type,
            EntityType::GUARDIAN | EntityType::ELDER_GUARDIAN
        ) {
            self.guardian_tick().await;
            return;
        }
        self.animal_tick().await;
        self.special_tick().await;
        if living.entity.entity_type == EntityType::BEE && self.bee_step().await {
            return;
        }
        if self.ride_tick(server).await {
            return;
        }
        let mut goals = self.goals.lock().await;
        for (goal, running) in goals.iter_mut() {
            if *running {
                if goal.should_continue(self).await {
                    goal.tick(self).await;
                } else {
                    *running = false;
                }
            } else {
                *running = goal.can_start(self).await;
            }
        }
        drop(goals);
        if self.fuse.load(Relaxed) >= 30 {
            super::ai::goal::target_goal::detonate(self, server).await;
            return;
        }
        self.follow_leash().await;
        // Iron Golem village defense: attacks nearby hostile mobs with heavy upward knockback.
        if living.entity.entity_type == EntityType::IRON_GOLEM {
            let world = living.entity.world.read().await.clone();
            let tick = world.level_time.lock().await.world_age;
            if tick % 10 == 0 {
                let my_pos = living.entity.pos.load();
                let target = {
                    let entities = world.entities.read().await;
                    entities
                        .values()
                        .filter(|other| {
                            let oe = other.get_entity();
                            oe.entity_id != living.entity.entity_id
                                && other
                                    .get_living_entity()
                                    .is_some_and(|l| l.health.load() > 0.0)
                                && matches!(
                                    oe.entity_type.resource_name,
                                    "zombie"
                                        | "husk"
                                        | "drowned"
                                        | "zombie_villager"
                                        | "skeleton"
                                        | "stray"
                                        | "bogged"
                                        | "spider"
                                        | "cave_spider"
                                        | "pillager"
                                        | "vindicator"
                                        | "ravager"
                                        | "witch"
                                        | "evoker"
                                        | "vex"
                                        | "slime"
                                        | "magma_cube"
                                )
                                && oe.pos.load().squared_distance_to_vec(my_pos) <= 256.0
                        })
                        .min_by(|a, b| {
                            my_pos
                                .squared_distance_to_vec(a.get_entity().pos.load())
                                .total_cmp(
                                    &my_pos.squared_distance_to_vec(b.get_entity().pos.load()),
                                )
                        })
                        .cloned()
                };
                if let Some(hostile) = target {
                    let hp = hostile.get_entity().pos.load();
                    let dist_sq = my_pos.squared_distance_to_vec(hp);
                    if dist_sq <= 10.24 {
                        world
                            .broadcast_packet_all(
                                &pumpkin_protocol::client::play::CEntityAnimation::new(
                                    living.entity.entity_id.into(),
                                    pumpkin_protocol::client::play::Animation::SwingMainArm as u8,
                                ),
                            )
                            .await;
                        if hostile
                            .damage(15.0, pumpkin_data::damage::DamageType::MOB_ATTACK)
                            .await
                        {
                            hostile
                                .get_entity()
                                .set_velocity(Vector3::new(0.0, 0.5, 0.0))
                                .await;
                        }
                    } else {
                        self.navigator
                            .lock()
                            .await
                            .set_progress(super::ai::path::NavigatorGoal {
                                current_progress: my_pos,
                                destination: hp,
                                speed: 0.25,
                            });
                    }
                }
            }
        }
        if pumpkin_config::advanced_config().mob_ai.boss_ai_enabled
            && matches!(
                living.entity.entity_type,
                EntityType::ENDER_DRAGON | EntityType::WITHER
            )
        {
            let world = living.entity.world.read().await.clone();
            let tick = world.level_time.lock().await.world_age;
            if tick % 20 == 0 {
                let max_hp = living
                    .entity
                    .entity_type
                    .max_health
                    .unwrap_or(200.0)
                    .max(1.0);
                let frac = (living.health.load() / max_hp).clamp(0.0, 1.0);
                let bar = crate::world::bossbar::Bossbar {
                    uuid: living.entity.entity_uuid,
                    title: pumpkin_util::text::TextComponent::text(
                        if living.entity.entity_type == EntityType::ENDER_DRAGON {
                            "Ender Dragon"
                        } else {
                            "Wither"
                        },
                    ),
                    health: frac,
                    color: if living.entity.entity_type == EntityType::ENDER_DRAGON {
                        crate::world::bossbar::BossbarColor::Pink
                    } else {
                        crate::world::bossbar::BossbarColor::Purple
                    },
                    division: crate::world::bossbar::BossbarDivisions::NoDivision,
                    flags: if living.entity.entity_type == EntityType::ENDER_DRAGON {
                        crate::world::bossbar::BossbarFlags::DragonBar
                    } else {
                        crate::world::bossbar::BossbarFlags::DarkenSky
                    },
                };
                let pos = living.entity.pos.load();
                for pl in world.nearby_player_list(pos, 120.0).await {
                    pl.send_bossbar(&bar).await;
                }
            }
        }
        let mut navigator = self.navigator.lock().await;
        navigator.tick(&self.living_entity).await;
    }

    async fn damage(&self, amount: f32, kind: pumpkin_data::damage::DamageType) -> bool {
        self.damage_with_breach(amount, kind, 0).await
    }
    fn get_entity(&self) -> &Entity {
        &self.living_entity.entity
    }

    fn get_living_entity(&self) -> Option<&LivingEntity> {
        (!super::animals::frame(self.living_entity.entity.entity_type.resource_name))
            .then_some(&self.living_entity)
    }
}

pub async fn from_type(
    entity_type: EntityType,
    position: Vector3<f64>,
    world: &Arc<World>,
) -> Arc<dyn EntityBase> {
    from_entity(world.create_entity(position, entity_type)).await
}
pub(crate) fn accepts_armor(n: &str) -> bool {
    matches!(
        n,
        "zombie"
            | "zombie_villager"
            | "husk"
            | "drowned"
            | "zombified_piglin"
            | "skeleton"
            | "stray"
            | "bogged"
            | "wither_skeleton"
            | "piglin"
            | "piglin_brute"
    )
}

pub(crate) async fn from_entity(entity: Entity) -> Arc<dyn EntityBase> {
    from_entity_reserving(entity, [false; 6], None).await
}

// Saved equipment takes precedence over a fresh natural armor roll on reload.
pub(super) async fn from_entity_reserving(
    entity: Entity,
    occupied: [bool; 6],
    saved_regional: Option<f32>,
) -> Arc<dyn EntityBase> {
    let entity_type = entity.entity_type;
    let world = entity.world.read().await.clone();
    let (difficulty, current_special) = world.regional_difficulty_at(entity.pos.load()).await;
    let special_multiplier = saved_regional
        .filter(|v| v.is_finite())
        .map_or(current_special, |v| v.clamp(0.0, 1.0));
    let mut natural_gear = drops::equipment(&entity, difficulty, special_multiplier);
    if accepts_armor(entity_type.resource_name) {
        natural_gear
            .retain(|(slot, _)| !matches!(*slot as usize, 2..=5) || !occupied[*slot as usize]);
    }
    let mob = MobEntity {
        natural_gear,
        regional_difficulty: special_multiplier,
        special: Default::default(),
        fuse: Default::default(),
        effect_ticks: std::sync::atomic::AtomicU32::new(0),
        from_spawner: std::sync::atomic::AtomicBool::new(false),
        has_riders: std::sync::atomic::AtomicBool::new(false),
        shell: Default::default(),
        ride: Default::default(),
        animal: Default::default(),
        living_entity: LivingEntity::new(entity),
        goals: Mutex::new(vec![]),
        navigator: Mutex::new(Navigator::default()),
    };
    if let Some(range) = TargetGoal::range_for(entity_type.resource_name) {
        mob.goal(TargetGoal::new(range)).await;
    }
    Arc::new(mob)
}

impl MobEntity {
    pub async fn goal<T: Goal + 'static>(&self, goal: T) {
        self.goals.lock().await.push((Arc::new(goal), false));
    }
}

impl MobEntity {
    pub(super) async fn damage_with_breach(
        &self,
        amount: f32,
        kind: pumpkin_data::damage::DamageType,
        breach: u8,
    ) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        let living = &self.living_entity;
        if living.entity.entity_type == EntityType::TNT_MINECART
            && amount > 0.
            && living.health.load() > 0.
        {
            use pumpkin_data::damage::DamageType as D;
            let ride = self.ride.lock().await;
            if ride.tnt_fuse.is_some() {
                return false;
            }
            let fast = ride.velocity.0.hypot(ride.velocity.1) >= 0.1;
            drop(ride);
            if matches!(
                kind,
                D::IN_FIRE
                    | D::ON_FIRE
                    | D::LAVA
                    | D::CAMPFIRE
                    | D::HOT_FLOOR
                    | D::EXPLOSION
                    | D::PLAYER_EXPLOSION
                    | D::LIGHTNING_BOLT
            ) || (fast && amount >= living.health.load())
            {
                let short = rand::random::<u32>() % 20 + rand::random::<u32>() % 20;
                self.prime_cart(short).await;
                return true;
            }
        }
        if living.entity.entity_type == EntityType::END_CRYSTAL {
            return amount > 0. && living.health.swap(0.) > 0.;
        }
        if pumpkin_config::advanced_config().mob_ai.enderman_teleport
            && living.entity.entity_type == EntityType::ENDERMAN
            && matches!(
                kind,
                pumpkin_data::damage::DamageType::ARROW
                    | pumpkin_data::damage::DamageType::TRIDENT
                    | pumpkin_data::damage::DamageType::THROWN
            )
        {
            return false;
        }
        if living.entity.entity_type == EntityType::WOLF
            && let Some(hit) = self.wolf_guard(amount, kind).await
        {
            return hit;
        }
        let species = living.entity.entity_type;
        let shulker = species == EntityType::SHULKER;
        let closed = shulker && !self.shell.open.load(Relaxed);
        if closed && kind == pumpkin_data::damage::DamageType::ARROW {
            return false;
        }
        let Some(multiplier) = living.damage_multiplier(kind).await else {
            return false;
        };
        if multiplier <= 0.0 {
            return false;
        }
        let (defense, toughness) = if super::survival::bypasses_armor(kind) {
            (0., 0.)
        } else if closed {
            (20., 0.)
        } else if pumpkin_config::advanced_config()
            .survival
            .vanilla_armor_formula
        {
            self.worn_armor().await
        } else {
            (0., 0.)
        };
        // Compare raw hits first. Armor only applies to the excess during immunity.
        let Some(raw) = living.damage_after_cooldown(amount) else {
            return false;
        };
        let damage = super::survival::after_armor(raw, defense, toughness, breach) * multiplier;
        let hit = living.apply_mitigated_damage(damage, kind).await;
        if hit
            && !closed
            && !super::survival::bypasses_armor(kind)
            && defense > 0.0
            && pumpkin_config::advanced_config()
                .survival
                .vanilla_armor_formula
        {
            self.damage_worn_armor(raw).await;
        }
        if shulker && hit && living.health.load() < 15. && rand::random::<u8>() % 4 == 0 {
            self.shell.escape.store(true, Relaxed);
        }
        hit
    }

    async fn worn_armor(&self) -> (f32, f32) {
        use pumpkin_protocol::client::play::EquipmentSlot::{
            Body, Chest, Feet, Head, Legs, MainHand, OffHand,
        };
        let entity = &self.living_entity.entity;
        let name = entity.entity_type.resource_name;
        let base_armor = super::survival::intrinsic_mob_armor(
            name,
            entity.spawn_data.load(std::sync::atomic::Ordering::Relaxed),
        );
        let mut def = super::survival::ArmorAccum::new();
        let mut tough = super::survival::ArmorAccum::new();

        if entity.entity_type == EntityType::HORSE {
            // Read the equipped slot, not the last equipment packet sent to viewers.
            if let Some(storage) = self.ride.lock().await.storage.clone() {
                let menu = storage.lock().await;
                if let Some(stack) = menu.all_slots_ref().get(1).and_then(|s| *s) {
                    super::survival::accumulate_item_armor(stack, Body, &mut def, &mut tough);
                }
            }
            return (def.finish(base_armor, 30.0), tough.finish(0.0, 20.0));
        }

        let broken = {
            let animal = self.animal.lock().await;
            if accepts_armor(name) {
                const SLOTS: [pumpkin_protocol::client::play::EquipmentSlot; 6] =
                    [MainHand, OffHand, Feet, Legs, Chest, Head];
                for (idx, slot) in SLOTS.into_iter().enumerate() {
                    if let Some(stack) = &animal.gear[idx]
                        && (idx >= 2 || !stack.patch.added.is_empty())
                    {
                        super::survival::accumulate_item_armor(stack, slot, &mut def, &mut tough);
                    }
                }
            }
            animal.natural_broken
        };
        for (slot, stack) in &self.natural_gear {
            if let Some(idx) = armor_slot_index(*slot)
                && (broken & (1 << idx)) != 0
            {
                continue;
            }
            if matches!(slot, Feet | Legs | Chest | Head) || !stack.patch.added.is_empty() {
                super::survival::accumulate_item_armor(stack, *slot, &mut def, &mut tough);
            }
        }
        (def.finish(base_armor, 30.0), tough.finish(0.0, 20.0))
    }

    async fn damage_worn_armor(&self, raw: f32) {
        use pumpkin_protocol::client::play::EquipmentSlot::{Chest, Feet, Head, Legs};
        let name = self.living_entity.entity.entity_type.resource_name;
        let has_gear_slots = accepts_armor(name);
        if !has_gear_slots && self.natural_gear.is_empty() {
            return;
        }
        let amount = (raw / 4.0).floor().max(1.0) as u32;
        let mut broken_slots: Vec<pumpkin_protocol::client::play::EquipmentSlot> = Vec::new();
        {
            let mut animal = self.animal.lock().await;
            let roll_wear = |stack: &pumpkin_world::item::ItemStack, cur: u32, max: u32| -> u32 {
                let unbreaking = super::enchanting::level(stack, "unbreaking");
                if unbreaking == 0 {
                    return amount;
                }
                use rand::Rng;
                let mut rng = rand::thread_rng();
                let mut actual = 0u32;
                let remaining = max.saturating_sub(cur);
                for _ in 0..amount {
                    if rng.gen_ratio(3, 5) || rng.gen_ratio(1, u32::from(unbreaking) + 1) {
                        actual += 1;
                        if actual >= remaining {
                            break;
                        }
                    }
                }
                actual
            };

            if has_gear_slots {
                const ARMOR_SLOTS: [(usize, pumpkin_protocol::client::play::EquipmentSlot); 4] =
                    [(2, Feet), (3, Legs), (4, Chest), (5, Head)];
                for (gear_idx, slot) in ARMOR_SLOTS {
                    if let Some(stack) = animal.gear[gear_idx].as_mut()
                        && super::survival::item_provides_armor(stack, slot)
                        && let Some(max) = super::survival::durability_limit(stack)
                    {
                        let cur = super::survival::get_item_damage(stack);
                        let actual = roll_wear(stack, cur, max);
                        if actual > 0 {
                            let next = cur.saturating_add(actual);
                            if next >= max {
                                animal.gear[gear_idx] = None;
                                broken_slots.push(slot);
                            } else {
                                super::survival::set_item_damage(stack, next);
                            }
                        }
                    }
                }
            }

            for (slot, stack) in &self.natural_gear {
                let Some(idx) = armor_slot_index(*slot) else {
                    continue;
                };
                if (animal.natural_broken & (1 << idx)) != 0 {
                    continue;
                }
                if !super::survival::item_provides_armor(stack, *slot) {
                    continue;
                }
                let Some(max) = super::survival::durability_limit(stack) else {
                    continue;
                };
                let cur = super::survival::get_item_damage(stack).max(animal.natural_wear[idx]);
                let actual = roll_wear(stack, cur, max);
                if actual > 0 {
                    let next = cur.saturating_add(actual);
                    if next >= max {
                        animal.natural_broken |= 1 << idx;
                        broken_slots.push(*slot);
                    } else {
                        animal.natural_wear[idx] = next;
                    }
                }
            }
        }
        if !broken_slots.is_empty() {
            let air = pumpkin_world::item::ItemStack::new(0, pumpkin_data::item::Item::AIR);
            let changes: Vec<_> = broken_slots
                .into_iter()
                .map(|slot| (slot, air.clone()))
                .collect();
            self.living_entity.send_equipment_changes(&changes).await;
            self.living_entity
                .entity
                .play_sound(pumpkin_data::sound::Sound::EntityItemBreak)
                .await;
        }
    }
}

pub(crate) const fn armor_slot_index(
    slot: pumpkin_protocol::client::play::EquipmentSlot,
) -> Option<usize> {
    use pumpkin_protocol::client::play::EquipmentSlot::*;
    match slot {
        Feet => Some(0),
        Legs => Some(1),
        Chest => Some(2),
        Head => Some(3),
        _ => None,
    }
}
