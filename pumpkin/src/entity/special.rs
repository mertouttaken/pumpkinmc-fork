use super::{
    EntityBase,
    ai::{
        goal::target_goal::{scaled_damage, visible},
        path::NavigatorGoal,
    },
    living::LivingEntity,
    mob::{self, MobEntity},
    player::Player,
};
use crate::{
    block::drop_stack,
    server::Server,
    world::{BlockFlags, World},
};
use pumpkin_data::{
    block::Block,
    damage::DamageType,
    entity::{EffectType as E, EntityType as T},
    item::Item,
    sound::{Sound, SoundCategory},
};
use pumpkin_protocol::{
    client::play::{EquipmentSlot, MetaDataType as M, Metadata},
    codec::var_int::VarInt,
};
use pumpkin_util::{Difficulty, GameMode, math::position::BlockPos};
use pumpkin_world::item::ItemStack;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::Relaxed},
};

#[derive(Default)]
pub(crate) struct Special {
    pub(super) variant: AtomicBool,
    pub(super) timer: AtomicU32,
    pub(super) beam: AtomicI32,
    ticks: AtomicU32,
}

impl LivingEntity {
    pub(super) async fn infested_hit(&self) {
        if !self.has_effect(E::Infested).await || rand::random::<f32>() >= 0.1 {
            return;
        }
        let w = self.entity.world.read().await.clone();
        for _ in 0..=u8::from(rand::random::<bool>()) {
            let fish = mob::from_type(
                T::SILVERFISH,
                self.entity.pos.load().add_raw(0., 0.4, 0.),
                &w,
            )
            .await;
            w.spawn_entity(fish).await;
        }
    }
    pub(crate) async fn death_effects(&self) {
        if !self.has_effects.load(Relaxed) {
            return;
        }
        // Consume triggers before awaiting world writes so repeated death callbacks cannot pay out twice.
        let (gust, web, ooze) = {
            let mut effects = self.active_effects.lock().await;
            let res = (
                effects.remove(&E::WindCharged).is_some(),
                effects.remove(&E::Weaving).is_some(),
                effects.remove(&E::Oozing).is_some(),
            );
            self.has_effects.store(!effects.is_empty(), Relaxed);
            res
        };
        if !gust && !web && !ooze {
            return;
        }
        let e = &self.entity;
        let w = e.world.read().await.clone();
        let pos = e.pos.load();
        if gust {
            w.play_sound(
                Sound::EntityWindChargeWindBurst,
                SoundCategory::Neutral,
                &pos,
            )
            .await;
            let mut targets: Vec<Arc<dyn EntityBase>> = w
                .entities
                .read()
                .await
                .values()
                .filter(|x| {
                    x.get_living_entity().is_some()
                        && x.get_entity().entity_id != e.entity_id
                        && x.get_entity().pos.load().squared_distance_to_vec(pos) < 16.
                })
                .cloned()
                .collect();
            for p in w.nearby_player_list(pos, 4.).await {
                if p.entity_id() != e.entity_id && p.gamemode.load() != GameMode::Spectator {
                    targets.push(p);
                }
            }
            for target in targets {
                let other = target.get_entity();
                let d = other.pos.load().add_raw(0., 0.6, 0.).sub(&pos);
                let r = d.length().max(0.2);
                let scale = (1. - r / 4.).max(0.) / r;
                other
                    .set_velocity(
                        other
                            .velocity
                            .load()
                            .add(&d.multiply(scale, scale, scale))
                            .add_raw(0., 0.4, 0.),
                    )
                    .await;
            }
        }
        if web
            && (e.entity_type == T::PLAYER
                || w.gamerules
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .mob_griefing)
        {
            use rand::seq::SliceRandom;
            let mut cells = vec![];
            for y in 0..=1 {
                for x in -1..=1 {
                    for z in -1..=1 {
                        cells.push(BlockPos(e.block_pos.load().0.add_raw(x, y, z)));
                    }
                }
            }
            cells.shuffle(&mut rand::thread_rng());
            let mut left = 2 + u8::from(rand::random::<bool>());
            for cell in cells {
                if w.get_block_state(&cell.down())
                    .await
                    .is_ok_and(|s| s.is_solid)
                    && w.replace_block_state(
                        &cell,
                        Block::AIR.default_state_id,
                        Block::COBWEB.default_state_id,
                        BlockFlags::NOTIFY_ALL,
                    )
                    .await
                {
                    left -= 1;
                    if left == 0 {
                        break;
                    }
                }
            }
        }
        if ooze && e.entity_type != T::SLIME {
            for dx in [-0.55, 0.55] {
                let slime = mob::from_type(T::SLIME, pos.add_raw(dx, 0., 0.), &w).await;
                if let Some(m) = slime.mob() {
                    m.special.variant.store(true, Relaxed);
                    m.living_entity.health.store(4.);
                }
                w.spawn_entity(slime).await;
            }
        }
    }
}
// Keep the location reserved through insertion without holding a lock across awaits.
struct CrystalPlacement<'a>(&'a World, BlockPos);

impl Drop for CrystalPlacement<'_> {
    fn drop(&mut self) {
        self.0
            .crystal_placements
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.1);
    }
}

async fn crystal_space_clear(w: &World, at: BlockPos) -> bool {
    use pumpkin_util::math::boundingbox::BoundingBox;
    let top = at.up();
    if !w
        .get_block(&at)
        .await
        .is_ok_and(|b| matches!(b.name, "bedrock" | "obsidian"))
        || !w.get_block_state(&top).await.is_ok_and(|s| s.air)
        || !w.get_block_state(&top.up()).await.is_ok_and(|s| s.air)
    {
        return false;
    }
    let bounds = BoundingBox::new(
        BoundingBox::from_block(&top).min,
        BoundingBox::from_block(&top.up()).max,
    );
    if w.entities
        .read()
        .await
        .values()
        .any(|v| v.get_entity().bounding_box.load().intersects(&bounds))
    {
        return false;
    }
    !w.players.read().await.values().any(|v| {
        v.living_entity
            .entity
            .bounding_box
            .load()
            .intersects(&bounds)
    })
}

fn sniffer_diggable(block: &Block) -> bool {
    use pumpkin_data::tag::{RegistryKey, get_tag_values};
    get_tag_values(RegistryKey::Block, "minecraft:sniffer_diggable_block")
        .is_some_and(|values| values.contains(&block.name))
}

impl Player {
    pub(crate) async fn place_crystal(&self, at: BlockPos, slot: usize, s: &ItemStack) {
        if !matches!(
            self.gamemode.load(),
            GameMode::Survival | GameMode::Creative
        ) {
            return;
        }
        let w = self.world().await;
        if !w
            .crystal_placements
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(at)
        {
            return;
        }
        let _reservation = CrystalPlacement(&w, at);
        if !crystal_space_clear(&w, at).await || !self.consume_one(slot, s, None).await {
            return;
        }
        let crystal = mob::from_type(T::END_CRYSTAL, at.up().to_f64(), &w).await;
        if crystal_space_clear(&w, at).await && w.spawn_entity(crystal).await {
            w.check_dragon_ritual(at).await;
        } else if self.gamemode.load() != GameMode::Creative {
            self.return_stack(ItemStack {
                item_count: 1,
                ..s.clone()
            })
            .await;
        }
    }
}
impl MobEntity {
    pub(crate) async fn struck(&self, w: &Arc<World>) -> bool {
        let e = &self.living_entity.entity;
        if self.living_entity.health.load() <= 0. {
            return true;
        }
        match e.entity_type {
            T::CREEPER => {
                self.special.variant.store(true, Relaxed);
                e.send_meta_data(&[Metadata::new(17, M::Boolean, true)])
                    .await;
            }
            T::MOOSHROOM => {
                let brown = !self.special.variant.fetch_xor(true, Relaxed);
                e.send_meta_data(&[Metadata::new(
                    17,
                    M::String,
                    if brown { "brown" } else { "red" },
                )])
                .await;
            }
            T::PIG | T::VILLAGER => {
                if matches!(w.current_difficulty(), Difficulty::Peaceful) {
                    return false;
                }
                // Guard against concurrent double lightning conversion on the same mob.
                if self.special.variant.swap(true, Relaxed) {
                    return true;
                }
                let is_pig = e.entity_type == T::PIG;
                let kind = if is_pig {
                    T::ZOMBIFIED_PIGLIN
                } else {
                    T::WITCH
                };
                let new = mob::from_type(kind, e.pos.load(), w).await;
                let old_age = self.animal.lock().await.age;
                let old_effects = self.living_entity.active_effects.lock().await.clone();
                if let Some(m) = new.mob() {
                    m.from_spawner
                        .store(self.from_spawner.load(Relaxed), Relaxed);
                    m.living_entity
                        .last_player_hit
                        .store(self.living_entity.last_player_hit.load());
                    let ne = &m.living_entity.entity;
                    ne.yaw.store(e.yaw.load());
                    ne.head_yaw.store(e.head_yaw.load());
                    ne.pitch.store(e.pitch.load());
                    ne.velocity.store(e.velocity.load());
                    ne.invulnerable.store(e.invulnerable.load(Relaxed), Relaxed);
                    if let Some(name) = e.custom_name_clone() {
                        ne.set_custom_name(name, e.persistent.load(Relaxed));
                    } else if e.persistent.load(Relaxed) {
                        ne.persistent.store(true, Relaxed);
                    }

                    let old_max = e.entity_type.max_health.unwrap_or(20.).max(1.);
                    let new_max = kind.max_health.unwrap_or(20.).max(1.);
                    let ratio = (self.living_entity.health.load() / old_max).clamp(0.05, 1.0);
                    m.living_entity.health.store((new_max * ratio).min(new_max));
                    m.living_entity
                        .looting
                        .store(self.living_entity.looting.load(Relaxed), Relaxed);
                    m.living_entity
                        .player_hit_ticks
                        .store(self.living_entity.player_hit_ticks.load(Relaxed), Relaxed);
                    m.living_entity
                        .burning
                        .store(self.living_entity.burning.load(Relaxed), Relaxed);
                    let has_old_effects = !old_effects.is_empty();
                    *m.living_entity.active_effects.lock().await = old_effects;
                    m.living_entity.has_effects.store(has_old_effects, Relaxed);
                    if is_pig && old_age < 0 {
                        m.animal.lock().await.age = old_age;
                    }
                }
                // Replace in place so a full chunk need not admit a second entity.
                // The new species must still satisfy its own configured limit.
                let committed = {
                    let mut animal = self.animal.lock().await;
                    let mut entities = w.entities.write().await;
                    let next = new.get_entity();
                    if self.living_entity.health.load() > 0.
                        && entities
                            .get(&e.entity_uuid)
                            .is_some_and(|v| v.get_entity().entity_id == e.entity_id)
                        && !entities.contains_key(&next.entity_uuid)
                        && e.chunk_pos.load() == next.chunk_pos.load()
                        && World::can_admit(&entities, new.as_ref(), Some(e.entity_id))
                    {
                        entities.remove(&e.entity_uuid);
                        entities.insert(next.entity_uuid, new.clone());
                        Some(is_pig && std::mem::take(&mut animal.saddle))
                    } else {
                        None
                    }
                };
                if let Some(saddled) = committed {
                    e.release_leash(None).await;
                    e.forget_all().await;
                    w.publish_spawn(new.as_ref()).await;
                    if is_pig
                        && old_age < 0
                        && let Some(m) = new.mob()
                    {
                        m.living_entity
                            .entity
                            .send_meta_data(&[Metadata::new(16, M::Boolean, true)])
                            .await;
                    }
                    if saddled {
                        drop_stack(w, &e.block_pos.load(), ItemStack::new(1, Item::SADDLE)).await;
                    }
                    return true;
                }
                self.special.variant.store(false, Relaxed);
            }
            _ => {}
        }
        false
    }
    pub(super) async fn crystal_tick(&self, server: &Server) {
        let e = &self.living_entity.entity;
        let w = e.world.read().await.clone();
        if self.living_entity.health.load() <= 0. {
            if !self.special.variant.swap(true, Relaxed) {
                e.remove().await;
                let break_blocks = pumpkin_config::advanced_config()
                    .blocks
                    .end_crystal_block_damage;
                w.entity_explosion(
                    server,
                    e.entity_id,
                    e.pos.load(),
                    6.,
                    false,
                    break_blocks,
                    false,
                )
                .await;
            }
            return;
        }
        if self.special.ticks.fetch_add(1, Relaxed) % 10 != 0 {
            return;
        }
        let dragon = w
            .entities
            .read()
            .await
            .values()
            .find(|x| {
                x.get_entity().entity_type == T::ENDER_DRAGON
                    && x.get_entity()
                        .pos
                        .load()
                        .squared_distance_to_vec(e.pos.load())
                        <= 1024.
                    && x.get_living_entity().is_some_and(|l| l.health.load() > 0.)
            })
            .cloned();
        let beam = dragon.as_ref().map(|d| d.get_entity().block_pos.load());
        if let Some(dragon) = dragon
            && let Some(l) = dragon.get_living_entity()
        {
            let max = l.entity.entity_type.max_health.unwrap_or(200.);
            if l.health.load() < max {
                l.set_health((l.health.load() + 1.).min(max)).await;
            }
        }
        e.send_meta_data(&[Metadata::new(8, M::OptionalBlockPos, beam)])
            .await;
    }
    pub(super) async fn guardian_tick(&self) {
        let e = &self.living_entity.entity;
        let w = e.world.read().await.clone();
        let elder = e.entity_type == T::ELDER_GUARDIAN;
        let tick = self.special.ticks.fetch_add(1, Relaxed);
        let prev = self.special.beam.load(Relaxed);
        let peace = matches!(w.current_difficulty(), Difficulty::Peaceful);
        let pos = e.pos.load();
        let mut target = None;
        if !peace {
            let pulse = elder && tick % 1200 == 0;
            let mut best = 256.;
            for p in w
                .nearby_player_list(pos, if pulse { 50. } else { 16. })
                .await
                .into_iter()
            {
                if !p.has_client_loaded()
                    || !matches!(p.gamemode.load(), GameMode::Survival | GameMode::Adventure)
                    || p.living_entity.health.load() <= 0.
                    || p.abilities.lock().await.invulnerable
                {
                    continue;
                }
                if pulse {
                    let already_strong = p
                        .living_entity
                        .get_effect(E::MiningFatigue)
                        .await
                        .is_some_and(|eff| eff.amplifier >= 2 && eff.duration >= 1200);
                    if !already_strong {
                        p.receive_effect(E::MiningFatigue, 6000, 2, 1.).await;
                        p.client
                            .enqueue_packet(&pumpkin_protocol::client::play::CGameEvent::new(
                                pumpkin_protocol::client::play::GameEvent::PlayElderGuardianMobAppearance,
                                0.0,
                            ))
                            .await;
                    }
                }
                let dist = p.position().squared_distance_to_vec(pos);
                if dist < best
                    && (elder || prev == p.entity_id() || dist >= 9.)
                    && (prev == 0 || p.entity_id() == prev)
                    && visible(
                        &w,
                        pos.add_raw(0., 0.5, 0.),
                        p.position().add_raw(0., 1., 0.),
                    )
                    .await
                {
                    best = dist;
                    target = Some(p);
                }
            }
        }
        let id = target.as_ref().map_or(0, |p| p.entity_id());
        if id != prev {
            self.special.beam.store(id, Relaxed);
            self.special.timer.store(0, Relaxed);
            e.send_meta_data(&[Metadata::new(17, M::Integer, VarInt(id))])
                .await;
        }
        if let Some(p) = target {
            e.look_at(p.position().add_raw(0., 1., 0.)).await;
            if self.special.timer.fetch_add(1, Relaxed) + 1 >= if elder { 60 } else { 80 } {
                let difficulty = w.current_difficulty();
                let mut magic = 1.0_f32;
                if matches!(difficulty, Difficulty::Hard) {
                    magic += 2.0;
                }
                if elder {
                    magic += 2.0;
                }
                let attack = scaled_damage(if elder { 8.0 } else { 6.0 }, &difficulty);
                p.take_hit(magic, DamageType::INDIRECT_MAGIC, false, Some(pos))
                    .await;
                p.take_hit(attack, DamageType::MOB_ATTACK, false, Some(pos))
                    .await;
                self.special.beam.store(0, Relaxed);
                self.special.timer.store(0, Relaxed);
                e.send_meta_data(&[Metadata::new(17, M::Integer, VarInt(0))])
                    .await;
            }
        } else {
            self.navigator.lock().await.tick(&self.living_entity).await;
        }
    }
}
impl MobEntity {
    pub(super) async fn music_near(&self, w: &World) -> bool {
        let pos = self.living_entity.entity.pos.load();
        let now = w.level_time.lock().await.world_age;
        let nearby = w
            .records
            .lock()
            .await
            .iter()
            .filter(|(p, until)| **until > now && p.to_f64().squared_distance_to_vec(pos) <= 100.)
            .map(|(p, _)| *p)
            .collect::<Vec<_>>();
        for p in nearby {
            if super::ai::path::loaded_state(w, p)
                .await
                .and_then(Block::from_state_id)
                .is_some_and(|b| b.name == "jukebox")
            {
                return true;
            }
        }
        false
    }
    pub(super) async fn sync_sample(&self, s: Option<ItemStack>) {
        let hand = if self.living_entity.entity.entity_type == T::ALLAY {
            EquipmentSlot::MainHand
        } else {
            EquipmentSlot::OffHand
        };
        self.living_entity
            .send_equipment_changes(&[(hand, s.unwrap_or(ItemStack::new(0, Item::AIR)))])
            .await;
    }
    pub(super) async fn special_tick(&self) {
        let e = &self.living_entity.entity;
        let kind = e.entity_type;
        if !matches!(kind, T::ALLAY | T::PIGLIN | T::SNIFFER) {
            return;
        }
        let w = e.world.read().await.clone();
        let tick = self.special.ticks.fetch_add(1, Relaxed);
        let pos = e.pos.load();
        let left = self
            .special
            .timer
            .try_update(Relaxed, Relaxed, |n| n.checked_sub(1))
            .unwrap_or(0);
        let grief = w
            .gamerules
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .mob_griefing;
        if kind == T::SNIFFER {
            let cooldown = self
                .special
                .beam
                .try_update(Relaxed, Relaxed, |n| (n > 0).then_some(n - 1))
                .unwrap_or(0);
            if !grief || self.animal.lock().await.age < 0 {
                if left > 0 || self.special.variant.load(Relaxed) {
                    self.special.timer.store(0, Relaxed);
                    self.special.variant.store(false, Relaxed);
                    e.send_meta_data(&[Metadata::new(17, M::SnifferState, VarInt(0))])
                        .await;
                }
                return;
            }
            let diggable_here = async |w: &World| -> bool {
                let floor = e.block_pos.load().down();
                super::ai::path::loaded_state(w, floor)
                    .await
                    .and_then(Block::from_state_id)
                    .is_some_and(|b| sniffer_diggable(&b))
            };
            if left == 0 {
                if cooldown == 0
                    && tick % 100 == 0
                    && rand::random::<u8>() % 8 == 0
                    && diggable_here(&w).await
                {
                    self.special.timer.store(200, Relaxed);
                }
            } else if left == 200 {
                e.send_meta_data(&[Metadata::new(17, M::SnifferState, VarInt(2))])
                    .await;
            } else if left == 160 {
                if diggable_here(&w).await {
                    e.send_meta_data(&[Metadata::new(17, M::SnifferState, VarInt(3))])
                        .await;
                } else {
                    self.special.timer.store(0, Relaxed);
                    e.send_meta_data(&[Metadata::new(17, M::SnifferState, VarInt(0))])
                        .await;
                }
            } else if left == 140 {
                if diggable_here(&w).await {
                    self.special.variant.store(true, Relaxed);
                    e.send_meta_data(&[Metadata::new(17, M::SnifferState, VarInt(5))])
                        .await;
                    w.play_sound(Sound::EntitySnifferDigging, SoundCategory::Neutral, &pos)
                        .await;
                } else {
                    self.special.timer.store(0, Relaxed);
                    e.send_meta_data(&[Metadata::new(17, M::SnifferState, VarInt(0))])
                        .await;
                }
            } else if left == 40 {
                if self.special.variant.load(Relaxed) && diggable_here(&w).await {
                    let seed = if rand::random() {
                        Item::TORCHFLOWER_SEEDS
                    } else {
                        Item::PITCHER_POD
                    };
                    let yaw = f64::from(e.yaw.load()).to_radians();
                    let head_cell = BlockPos::floored(
                        pos.x - yaw.sin() * 1.2,
                        pos.y + 0.1,
                        pos.z + yaw.cos() * 1.2,
                    );
                    let drop_at = if super::ai::path::loaded_state(&w, head_cell)
                        .await
                        .is_some_and(|id| {
                            pumpkin_world::block::registry::collision_shapes(id)
                                .is_some_and(|s| s.is_empty())
                        }) {
                        head_cell
                    } else {
                        e.block_pos.load()
                    };
                    drop_stack(&w, &drop_at, ItemStack::new(1, seed)).await;
                    w.play_sound(Sound::EntitySnifferDropSeed, SoundCategory::Neutral, &pos)
                        .await;
                    self.special.beam.store(
                        pumpkin_config::advanced_config()
                            .entities
                            .sniffer_dig_cooldown_ticks,
                        Relaxed,
                    );
                } else {
                    self.special.timer.store(0, Relaxed);
                    self.special.variant.store(false, Relaxed);
                    e.send_meta_data(&[Metadata::new(17, M::SnifferState, VarInt(0))])
                        .await;
                }
            } else if left == 20 {
                e.send_meta_data(&[Metadata::new(17, M::SnifferState, VarInt(6))])
                    .await;
            } else if left == 1 {
                self.special.variant.store(false, Relaxed);
                e.send_meta_data(&[Metadata::new(17, M::SnifferState, VarInt(0))])
                    .await;
            } else if (41..140).contains(&left) && left % 10 == 0 && !diggable_here(&w).await {
                self.special.timer.store(0, Relaxed);
                self.special.variant.store(false, Relaxed);
                e.send_meta_data(&[Metadata::new(17, M::SnifferState, VarInt(0))])
                    .await;
            }
            if left > 0 || self.special.variant.load(Relaxed) {
                self.navigator.lock().await.cancel();
            }
            return;
        }
        let allay = kind == T::ALLAY;
        if allay {
            // Decrement Allay's 6,000-tick amethyst duplication cooldown independently of throw delay.
            let _ = self
                .special
                .beam
                .try_update(Relaxed, Relaxed, |n| (n > 0).then_some(n - 1));
        }
        if !allay && left > 0 {
            self.navigator.lock().await.cancel();
            if left == 1 {
                let paid = self.animal.lock().await.gear[0].take();
                if paid.is_some_and(|s| s.item.id == Item::GOLD_INGOT.id) {
                    self.sync_sample(None).await;
                    drop_stack(&w, &e.block_pos.load(), barter()).await;
                }
            }
            return;
        }
        if tick % 5 != 0 {
            return;
        }
        if allay && tick % 20 == 0 {
            let music = self.music_near(&w).await;
            if self.special.variant.swap(music, Relaxed) != music {
                e.send_meta_data(&[Metadata::new(16, M::Boolean, music)])
                    .await;
            }
        }
        let (owner, sample, carrying_space, liked_nb) = {
            let mut a = self.animal.lock().await;
            if allay {
                if let Some((nb, rem)) = a.liked_noteblock {
                    a.liked_noteblock = (rem > 5).then_some((nb, rem - 5));
                }
                let Some(sample) = a.gear[0].clone() else {
                    return;
                };
                let max = sample.item.components.max_stack_size;
                let space = match a.gear[1].as_ref() {
                    None => max,
                    Some(held) if held == &sample => max.saturating_sub(held.item_count),
                    Some(_) => 0,
                };
                (a.owner, sample, space, a.liked_noteblock.map(|(p, _)| p))
            } else {
                if a.gear[0].is_some() || a.age < 0 {
                    return;
                }
                (None, ItemStack::new(1, Item::GOLD_INGOT), 1, None)
            }
        };
        let mut destination = None;
        let has_cargo = allay && carrying_space < sample.item.components.max_stack_size;
        if allay {
            let mut deliver_target = None;
            if let Some(nb) = liked_nb {
                let valid_nb = super::ai::path::loaded_state(&w, nb)
                    .await
                    .and_then(pumpkin_world::block::registry::get_block_id_by_state_id)
                    == Some(Block::NOTE_BLOCK.id);
                if valid_nb {
                    deliver_target = Some(nb.0.to_f64().add_raw(0.5, 1.2, 0.5));
                } else {
                    self.animal.lock().await.liked_noteblock = None;
                }
            }
            if deliver_target.is_none()
                && let Some(id) = owner
                && let Some(player) = w.get_player_by_uuid(id).await
            {
                deliver_target = Some(player.position().add_raw(0., 1., 0.));
            }
            if let Some(target_pos) = deliver_target {
                if has_cargo && pos.squared_distance_to_vec(target_pos) <= 9. {
                    let mut a = self.animal.lock().await;
                    // Keep the cargo reserved until the drop is inserted or merged.
                    if a.gear[0].as_ref() == Some(&sample)
                        && let Some(s) = a.gear[1].as_ref()
                        && super::item::ItemEntity::throw_stack(
                            &w,
                            pos.add_raw(0., 0.25, 0.),
                            target_pos,
                            s.clone(),
                        )
                        .await
                    {
                        a.gear[1] = None;
                        drop(a);
                        self.special.timer.store(60, Relaxed);
                        w.play_sound(Sound::EntityAllayItemThrown, SoundCategory::Neutral, &pos)
                            .await;
                    }
                } else if has_cargo || pos.squared_distance_to_vec(target_pos) > 36. {
                    destination = Some(target_pos);
                }
            }
        }
        if grief && carrying_space > 0 && (!allay || left == 0) {
            let max_dist_sq = if allay { 1024. } else { 81. };
            let found = {
                let entities = w.entities.read().await;
                entities
                    .items()
                    .iter()
                    .filter_map(|uuid| entities.get(uuid))
                    .filter(|v| v.dropped_item().is_some_and(|i| i.matches_sample(&sample)))
                    .filter_map(|v| {
                        let d = v.get_entity().pos.load().squared_distance_to_vec(pos);
                        (d < max_dist_sq).then(|| (d, v.clone()))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
            };
            if let Some((dist, item)) = found {
                let at = item.get_entity().pos.load();
                if dist <= 2.25 {
                    let mut a = self.animal.lock().await;
                    if allay && (a.owner != owner || a.gear[0].as_ref() != Some(&sample)) {
                        return;
                    }
                    let limit = if allay {
                        match a.gear[1].as_ref() {
                            None => sample.item.components.max_stack_size,
                            Some(held) if held == &sample => sample
                                .item
                                .components
                                .max_stack_size
                                .saturating_sub(held.item_count),
                            Some(_) => 0,
                        }
                    } else {
                        1
                    };
                    if limit > 0
                        && let Some(s) = item.dropped_item().unwrap().take_for_mob(limit).await
                    {
                        if allay {
                            if let Some(existing) = a.gear[1].as_mut()
                                && existing == &s
                            {
                                existing.item_count =
                                    existing.item_count.saturating_add(s.item_count);
                            } else {
                                a.gear[1] = Some(s);
                            }
                        } else {
                            a.gear[0] = Some(s.clone());
                            self.special.timer.store(120, Relaxed);
                            self.sync_sample(Some(s)).await;
                        }
                    }
                } else {
                    destination = Some(at);
                }
            }
        }
        if let Some(dest) = destination {
            self.navigator.lock().await.set_progress(NavigatorGoal {
                current_progress: pos,
                destination: dest,
                speed: if allay { 0.32 } else { 0.24 },
            });
        }
    }
}

fn barter() -> ItemStack {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    let roll = rng.gen_range(0..459);
    let (item, min, max) = match roll {
        0..=4 => (Item::ENCHANTED_BOOK, 1, 1),
        5..=12 => (Item::IRON_BOOTS, 1, 1),
        13..=20 => (Item::SPLASH_POTION, 1, 1),
        21..=28 => (Item::POTION, 1, 1),
        29..=38 => (Item::POTION, 1, 1),
        39..=48 => (Item::IRON_NUGGET, 10, 36),
        49..=58 => (Item::ENDER_PEARL, 2, 4),
        59..=78 => (Item::STRING, 3, 9),
        79..=98 => (Item::QUARTZ, 5, 12),
        99..=138 => (Item::OBSIDIAN, 1, 1),
        139..=178 => (Item::CRYING_OBSIDIAN, 1, 3),
        179..=218 => (Item::FIRE_CHARGE, 1, 1),
        219..=258 => (Item::LEATHER, 2, 4),
        259..=298 => (Item::SOUL_SAND, 2, 8),
        299..=338 => (Item::NETHER_BRICK, 2, 8),
        339..=378 => (Item::SPECTRAL_ARROW, 6, 12),
        379..=418 => (Item::GRAVEL, 8, 16),
        _ => (Item::BLACKSTONE, 8, 16),
    };
    let mut stack = ItemStack::new(rng.gen_range(min..=max), item);
    // Stored enchantments on books, active enchantments on boots.
    if roll < 13
        && let Some(id) = pumpkin_registry::SYNCED_REGISTRIES
            .enchantment
            .get_index_of("soul_speed")
    {
        stack.patch.added.push((
            if roll < 5 { 33 } else { 10 },
            vec![1, id as u8, rng.gen_range(1..=3), 1],
        ));
    } else if (13..39).contains(&roll) {
        stack
            .patch
            .added
            .push((41, vec![1, if roll < 29 { 11 } else { 0 }, 0, 0, 0]));
    }
    stack
}
