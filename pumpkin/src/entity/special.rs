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
    beam: AtomicI32,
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
        // Consume triggers before awaiting world writes so repeated death callbacks cannot pay out twice.
        let (gust, web, ooze) = {
            let mut effects = self.active_effects.lock().await;
            (
                effects.remove(&E::WindCharged).is_some(),
                effects.remove(&E::Weaving).is_some(),
                effects.remove(&E::Oozing).is_some(),
            )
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
            for p in w.get_nearby_players(pos, 4.).await.into_values() {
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
        if (!crystal_space_clear(&w, at).await || !w.spawn_entity(crystal).await)
            && self.gamemode.load() != GameMode::Creative
        {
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
                let kind = if e.entity_type == T::PIG {
                    T::ZOMBIFIED_PIGLIN
                } else {
                    T::WITCH
                };
                let new = mob::from_type(kind, e.pos.load(), w).await;
                if w.spawn_entity(new).await {
                    e.remove().await;
                    return true;
                }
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
                w.entity_explosion(server, e.entity_id, e.pos.load(), 6., None, false)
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
                .get_nearby_players(pos, if pulse { 50. } else { 16. })
                .await
                .into_values()
            {
                if !matches!(p.gamemode.load(), GameMode::Survival | GameMode::Adventure)
                    || p.living_entity.health.load() <= 0.
                {
                    continue;
                }
                if pulse {
                    p.receive_effect(E::MiningFatigue, 6000, 2, 1.).await;
                }
                let dist = p.position().squared_distance_to_vec(pos);
                if dist < best
                    && (elder || dist >= 9.)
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
                let damage = scaled_damage(if elder { 12. } else { 7. }, &w.current_difficulty());
                p.take_hit(damage, DamageType::MAGIC, false, Some(pos))
                    .await;
                self.special.beam.store(0, Relaxed);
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
            if w.get_block(&p).await.is_ok_and(|b| b.name == "jukebox") {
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
            if left > 120 {
                return;
            }
            if !grief || self.animal.lock().await.age < 0 {
                if left > 0 || self.special.variant.load(Relaxed) {
                    self.special.timer.store(0, Relaxed);
                    self.special.variant.store(false, Relaxed);
                    e.send_meta_data(&[Metadata::new(17, M::SnifferState, VarInt(0))])
                        .await;
                }
                return;
            }
            if left == 0 && tick % 100 == 0 && rand::random::<u8>() % 8 == 0 {
                self.special.timer.store(120, Relaxed);
            } else if left == 120 {
                e.send_meta_data(&[Metadata::new(17, M::SnifferState, VarInt(2))])
                    .await;
            } else if left == 80 {
                let floor = e.block_pos.load().down();
                if w.get_block(&floor)
                    .await
                    .is_ok_and(|b| sniffer_diggable(&b))
                {
                    self.special.variant.store(true, Relaxed);
                    e.send_meta_data(&[Metadata::new(17, M::SnifferState, VarInt(5))])
                        .await;
                }
            } else if left == 1 {
                if self.special.variant.swap(false, Relaxed)
                    && w.get_block(&e.block_pos.load().down())
                        .await
                        .is_ok_and(|b| sniffer_diggable(&b))
                {
                    let seed = if rand::random() {
                        Item::TORCHFLOWER_SEEDS
                    } else {
                        Item::PITCHER_POD
                    };
                    drop_stack(&w, &e.block_pos.load(), ItemStack::new(1, seed)).await;
                    self.special.timer.store(9600, Relaxed);
                }
                e.send_meta_data(&[Metadata::new(17, M::SnifferState, VarInt(0))])
                    .await;
            }
            if self.special.variant.load(Relaxed) {
                self.navigator.lock().await.cancel();
            }
            return;
        }
        let allay = kind == T::ALLAY;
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
        let (owner, sample, carrying) = {
            let a = self.animal.lock().await;
            if allay {
                let Some(sample) = a.gear[0].clone() else {
                    return;
                };
                (a.owner, sample, a.gear[1].is_some())
            } else {
                if a.gear[0].is_some() || a.age < 0 {
                    return;
                }
                (None, ItemStack::new(1, Item::GOLD_INGOT), false)
            }
        };
        let mut destination = None;
        if allay
            && let Some(id) = owner
            && let Some(player) = w.get_player_by_uuid(id).await
        {
            if pos.squared_distance_to_vec(player.position()) <= 9. {
                let mut a = self.animal.lock().await;
                if a.owner == owner
                    && let Some(s) = a.gear[1].take()
                {
                    drop(a);
                    player.return_stack(s).await;
                }
            } else {
                destination = Some(player.position().add_raw(0., 1., 0.));
            }
        }
        if grief && !carrying {
            let found = w
                .entities
                .read()
                .await
                .values()
                .filter(|v| v.dropped_item().is_some_and(|i| i.matches_sample(&sample)))
                .map(|v| {
                    (
                        v.get_entity().pos.load().squared_distance_to_vec(pos),
                        v.clone(),
                    )
                })
                .filter(|(d, _)| *d < if allay { 1024. } else { 81. })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((dist, item)) = found {
                let at = item.get_entity().pos.load();
                if dist <= 2.25 {
                    let mut a = self.animal.lock().await;
                    if allay && (a.owner != owner || a.gear[0].as_ref() != Some(&sample)) {
                        return;
                    }
                    if let Some(s) = item
                        .dropped_item()
                        .unwrap()
                        .take_for_mob(if allay {
                            sample.item.components.max_stack_size
                        } else {
                            1
                        })
                        .await
                    {
                        if allay {
                            a.gear[1] = Some(s);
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
