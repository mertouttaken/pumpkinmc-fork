use super::{
    Entity,
    animals::{Animal, horse},
    mob::{self, MobEntity},
    player::Player,
    riding::vehicle,
};
use crate::world::{
    World,
    rule_ticks::{RaidMember, RaidSave},
};
use pumpkin_data::{entity::EntityType, item::Item};
use pumpkin_protocol::{
    client::play::{CSetEntityMetadata, CSetEquipment, EquipmentSlot, MetaDataType, Metadata},
    codec::slot::Slot,
    ser::serializer::Serializer,
};
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::item::{ComponentPatch, ItemStack};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    io::{self, ErrorKind},
    sync::Arc,
};
use uuid::Uuid;

const FILE: &str = "pumpkin-mobs-v1.json";
#[derive(Serialize, Deserialize)]
struct Stack(String, u8, ComponentPatch);
impl Stack {
    fn save(s: &ItemStack) -> Self {
        Self(s.item.registry_key.into(), s.item_count, s.patch.clone())
    }
    fn load(self) -> io::Result<ItemStack> {
        let item = Item::from_registry_key(&self.0).ok_or(ErrorKind::InvalidData)?;
        if self.1 == 0 {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(ItemStack {
            item,
            item_count: self.1,
            patch: self.2,
        })
    }
}
#[derive(Serialize, Deserialize)]
pub(crate) struct Saved {
    id: String,
    kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    item_traits: Option<Box<mob::spawn_data::SpawnTraits>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    custom_name: Option<mob::spawn_data::SpawnName>,
    #[serde(default)]
    persistent: bool,
    #[serde(default)]
    variant: bool,
    #[serde(default)]
    from_spawner: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    regional_difficulty: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    villager_origin: Option<mob::villager::VillagerBiome>,
    #[serde(default)]
    timer: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    special_cooldown: Option<i32>,
    #[serde(default)]
    face: i32,
    #[serde(default)]
    rotation: i32,
    pos: [f64; 3],
    yaw: f32,
    pitch: f32,
    health: f32,
    owner: Option<String>,
    sit: bool,
    sheared: u32,
    age: i32,
    #[serde(default)]
    bee_data: Vec<u8>,
    #[serde(default)]
    nectar: bool,
    #[serde(default)]
    hive: Option<pumpkin_util::math::position::BlockPos>,
    #[serde(default)]
    flower: Option<pumpkin_util::math::position::BlockPos>,
    #[serde(default)]
    hive_cooldown: u16,
    love: u32,
    #[serde(default)]
    breeder: Option<Uuid>,
    temper: u8,
    #[serde(default)]
    saddle: bool,
    gear: [Option<Stack>; 6],
    cargo: Option<Vec<Option<Stack>>>,
    fuel: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tnt_fuse: Option<u32>,
}

#[derive(Deserialize)]
struct RaidFile {
    mobs: Vec<Saved>,
    raid_v1: RaidSave,
}

fn validate_raid_mobs(raid: &RaidSave, records: &[Saved]) -> io::Result<()> {
    let mut remaining = raid
        .members
        .values()
        .filter(|state| matches!(state, RaidMember::Alive))
        .count();
    for record in records {
        let id = Uuid::parse_str(&record.id).map_err(|_| ErrorKind::InvalidData)?;
        if let Some(member) = raid.members.get(&id) {
            if !matches!(member, RaidMember::Alive)
                || !matches!(
                    record.kind.as_str(),
                    "pillager" | "vindicator" | "witch" | "evoker" | "ravager"
                )
            {
                return Err(io::Error::new(
                    ErrorKind::InvalidData,
                    "Raid member conflicts with entity record",
                ));
            }
            remaining = remaining.checked_sub(1).ok_or(ErrorKind::InvalidData)?;
        }
    }
    if remaining != 0 {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Raid snapshot missing a living member",
        ));
    }
    Ok(())
}
impl World {
    pub async fn save_mobs(&self) -> io::Result<()> {
        let path = self.level.root().join(FILE);
        let raid = self.snapshot_raid().await;
        let mobs: Vec<_> = self.entities.read().await.values().cloned().collect();
        let mut records = Vec::new();
        for target in mobs {
            let Some(m) = target.mob() else {
                continue;
            };
            let e = target.get_entity();
            let kind = e.entity_type.resource_name;
            if !raid
                .as_ref()
                .is_some_and(|r| r.members.contains_key(&e.entity_uuid))
                && e.item_traits.get().is_none()
                && !e.has_custom_name()
                && !e.persistent.load(std::sync::atomic::Ordering::Relaxed)
                && !matches!(
                    kind,
                    "shulker"
                        | "creeper"
                        | "allay"
                        | "piglin"
                        | "end_crystal"
                        | "tadpole"
                        | "zombified_piglin"
                        | "villager"
                        | "witch"
                )
                && !super::animals::frame(kind)
                && !vehicle(kind)
                && kind != "armor_stand"
                && !super::animals::animal_kind(kind)
                && !(mob::accepts_armor(kind)
                    && m.animal.lock().await.gear[2..].iter().any(Option::is_some))
            {
                continue;
            }
            let health = m.living_entity.health.load();
            if health <= 0. {
                continue;
            }
            let pos = e.pos.load();
            let a = m.animal.lock().await;
            let r = m.ride.lock().await;
            let cargo = if let Some(c) = &r.storage {
                Some(
                    c.lock()
                        .await
                        .all_slots_ref()
                        .into_iter()
                        .map(|s| s.map(Stack::save))
                        .collect(),
                )
            } else {
                None
            };
            let custom_name = e.custom_name_clone();
            let persistent = e.persistent.load(std::sync::atomic::Ordering::Relaxed);
            records.push(Saved {
                id: e.entity_uuid.to_string(),
                kind: kind.into(),
                item_traits: e.item_traits.get().cloned().map(|mut data| {
                    data.hunting_cooldown = a.hunting_cooldown;
                    if let Some(name) = &custom_name {
                        data.name = Some(name.clone());
                    }
                    if persistent {
                        data.persistent = true;
                    }
                    data
                }),
                custom_name,
                persistent,
                villager_origin: e.villager_origin.get().copied(),
                from_spawner: m.from_spawner.load(std::sync::atomic::Ordering::Relaxed),
                regional_difficulty: (mob::accepts_armor(kind)
                    || matches!(kind, "pillager" | "vindicator"))
                .then_some(m.regional_difficulty),
                variant: m.special.variant.load(std::sync::atomic::Ordering::Relaxed),
                timer: m.special.timer.load(std::sync::atomic::Ordering::Relaxed),
                special_cooldown: matches!(kind, "sniffer" | "allay").then(|| {
                    m.special
                        .beam
                        .load(std::sync::atomic::Ordering::Relaxed)
                        .max(0)
                }),
                face: e.spawn_data.load(std::sync::atomic::Ordering::Relaxed),
                rotation: a.rotation,
                pos: [pos.x, pos.y, pos.z],
                yaw: e.yaw.load(),
                pitch: e.pitch.load(),
                health,
                owner: a.owner.map(|v| v.to_string()),
                sit: a.sit,
                sheared: a.sheared,
                age: a.age,
                bee_data: a.bee_data.clone(),
                nectar: a.nectar,
                hive: a.hive,
                flower: a.flower,
                hive_cooldown: a.hive_cooldown,
                love: a.love,
                breeder: a.breeder,
                temper: a.temper,
                saddle: a.saddle,
                gear: a.gear.each_ref().map(|s| s.as_ref().map(Stack::save)),
                cargo,
                fuel: r.fuel,
                tnt_fuse: r.tnt_fuse,
            });
        }
        // Inactive carts are never registered or ticked. Preserve their complete
        // records when rewriting the shared sidecar, including unopened cargo.
        let dormant = self
            .dormant_carts
            .get()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if let Some(raid_v1) = raid {
            validate_raid_mobs(&raid_v1, &records)?;
            // Store the wave and its entity set in the same atomic checkpoint entry.
            #[derive(Serialize)]
            struct ActiveSave<'a> {
                mobs: Vec<&'a Saved>,
                raid_v1: RaidSave,
            }
            let save = ActiveSave {
                mobs: records.iter().chain(dormant).collect(),
                raid_v1,
            };
            return pumpkin_world::data::write_atomic(&path, |file| {
                serde_json::to_writer(file, &save)?;
                Ok(())
            });
        }
        if records.is_empty() && dormant.is_empty() && !path.exists() {
            return Ok(());
        }
        pumpkin_world::data::write_atomic(&path, |file| {
            let mut writer = serde_json::Serializer::new(file);
            serde::Serializer::collect_seq(&mut writer, records.iter().chain(dormant))?;
            Ok(())
        })
    }
    pub async fn load_mobs(self: &Arc<Self>) -> io::Result<()> {
        let path = self.level.root().join(FILE);
        let data = match fs::read(path) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            v => v?,
        };
        let (records, raid) = if data.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{') {
            let RaidFile { mobs, raid_v1 } = serde_json::from_slice(&data)?;
            validate_raid_mobs(&raid_v1, &mobs)?;
            (mobs, Some(raid_v1))
        } else {
            (serde_json::from_slice::<Vec<Saved>>(&data)?, None)
        };
        let mut seen = HashSet::new();
        let mut dormant = Vec::new();
        for s in records {
            let id = Uuid::parse_str(&s.id).map_err(|_| ErrorKind::InvalidData)?;
            let kind = EntityType::from_name(&s.kind).ok_or(ErrorKind::InvalidData)?;
            let n = kind.resource_name;
            if !seen.insert(id)
                || s.health <= 0.
                || s.custom_name.as_ref().is_some_and(|name| !name.valid())
                || ((s.custom_name.is_some() || s.persistent)
                    && (kind.max_health.is_none()
                        || matches!(n, "player" | "end_crystal")
                        || vehicle(n)
                        || super::animals::frame(n)))
                || s.item_traits.as_ref().is_some_and(|data| {
                    !data.valid(n)
                        || Item::from_registry_key(&format!("{n}_spawn_egg")).is_none()
                            && !mob::spawn_data::aquatic(n)
                        || s.age != 0
                            && !super::animals::animal_kind(n)
                            && !matches!(n, "villager" | "tadpole")
                })
                || (!raid.as_ref().is_some_and(|r| r.members.contains_key(&id))
                    && s.item_traits.is_none()
                    && s.custom_name.is_none()
                    && !s.persistent
                    && !matches!(
                        n,
                        "shulker"
                            | "creeper"
                            | "allay"
                            | "piglin"
                            | "end_crystal"
                            | "tadpole"
                            | "zombified_piglin"
                            | "villager"
                            | "witch"
                    )
                    && !super::animals::frame(n)
                    && !vehicle(n)
                    && n != "armor_stand"
                    && !super::animals::animal_kind(n)
                    && !(mob::accepts_armor(n) && s.gear[2..].iter().any(Option::is_some)))
            {
                return Err(ErrorKind::InvalidData.into());
            }
            if s.tnt_fuse.is_some_and(|t| n != "tnt_minecart" || t > 1200) {
                return Err(ErrorKind::InvalidData.into());
            }
            if !pumpkin_config::advanced_config().minecarts.enabled(n) {
                dormant.push(s);
                continue;
            }
            let [x, y, z] = s.pos;
            let mut entity = Entity::new(id, self.clone(), Vector3::new(x, y, z), kind, false);
            if matches!(n, "villager" | "zombie_villager")
                && let Some(origin) = s.villager_origin
            {
                let _ = entity.villager_origin.set(origin);
            }
            if let Some(data) = s.item_traits {
                data.install(&mut entity).ok_or(ErrorKind::InvalidData)?;
            }
            if let Some(name) = s.custom_name {
                entity.set_custom_name(name, s.persistent);
            } else if s.persistent {
                entity
                    .persistent
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
            entity.set_rotation(s.yaw, s.pitch);
            entity
                .spawn_data
                .store(s.face, std::sync::atomic::Ordering::Relaxed);
            if n == "painting" {
                let face = pumpkin_world::block::BlockDirection::try_from(s.face)
                    .map_err(|_| ErrorKind::InvalidData)?;
                if !super::animals::painting_bounds(&entity, s.rotation as usize, face) {
                    return Err(ErrorKind::InvalidData.into());
                }
            }
            let target = mob::from_entity_reserving(
                entity,
                s.gear.each_ref().map(Option::is_some),
                s.regional_difficulty,
            )
            .await;
            let m = target.mob().ok_or(ErrorKind::InvalidData)?;
            m.living_entity.health.store(s.health);
            m.from_spawner
                .store(s.from_spawner, std::sync::atomic::Ordering::Relaxed);
            m.special
                .variant
                .store(s.variant, std::sync::atomic::Ordering::Relaxed);
            m.special
                .timer
                .store(s.timer, std::sync::atomic::Ordering::Relaxed);
            // Guardians use this field for a transient target ID, never persist that ID.
            if matches!(n, "sniffer" | "allay") {
                m.special.beam.store(
                    s.special_cooldown.unwrap_or_default().max(0),
                    std::sync::atomic::Ordering::Relaxed,
                );
            }
            let mut a = Animal {
                owner: s
                    .owner
                    .map(|v| Uuid::parse_str(&v))
                    .transpose()
                    .map_err(|_| ErrorKind::InvalidData)?,
                sit: s.sit,
                rotation: s.rotation,
                sheared: s.sheared,
                age: s.age,
                hunting_cooldown: target
                    .get_entity()
                    .item_traits
                    .get()
                    .map_or(0, |d| d.hunting_cooldown),
                bee_data: s.bee_data,
                nectar: s.nectar,
                hive: s.hive,
                flower: s.flower,
                hive_cooldown: s.hive_cooldown,
                love: s.love,
                breeder: s.breeder,
                temper: s.temper,
                saddle: s.saddle,
                ..Default::default()
            };
            for (slot, saved) in a.gear.iter_mut().zip(s.gear) {
                *slot = saved.map(Stack::load).transpose()?;
            }
            a.chest =
                (matches!(n, "donkey" | "mule") || super::animals::llama(n)) && a.gear[1].is_some();
            let mut r = m.ride.lock().await;
            r.fuel = s.fuel;
            r.tnt_fuse = s.tnt_fuse;
            if let Some(slots) = s.cargo {
                let storage = r.menu_for(target.get_entity(), a.chest);
                let mut menu = storage.lock().await;
                let current = menu.all_slots();
                if current.len() != slots.len() {
                    return Err(ErrorKind::InvalidData.into());
                }
                for (slot, saved) in current.into_iter().zip(slots) {
                    *slot = saved.map(Stack::load).transpose()?;
                }
                if horse(n) {
                    a.saddle = menu.all_slots_ref()[0].is_some();
                    r.armor = menu.all_slots_ref()[1].cloned();
                } else if super::animals::llama(n) {
                    r.armor = menu.all_slots_ref()[1].cloned();
                }
            }
            drop(r);
            *m.animal.lock().await = a;
            self.insert_entity(target, true).await;
        }
        log::info!(
            "Restored {} animals, stands and vehicles, {} disabled carts retained",
            seen.len() - dormant.len(),
            dormant.len()
        );
        if let Some(raid) = raid {
            self.restore_raid(raid).await?;
        }
        let _ = self.dormant_carts.set(dormant);
        Ok(())
    }
}
fn meta<T: Serialize>(buf: &mut Vec<u8>, index: u8, kind: MetaDataType, value: T) {
    Metadata::new(index, kind, value)
        .serialize(&mut Serializer::new(buf))
        .expect("entity metadata");
}
impl MobEntity {
    pub async fn send_state(&self, p: &Player) {
        let e = &self.living_entity.entity;
        let n = e.entity_type.resource_name;
        let mut buf = vec![];
        if n == "villager" {
            let world = e.world.read().await.clone();
            meta(
                &mut buf,
                18,
                MetaDataType::VillagerData,
                world.villager_appearance(e).await,
            );
        }
        let a = self.animal.lock().await;
        let mut equipment: Vec<_> = self
            .natural_gear
            .iter()
            .filter(|(slot, _)| {
                mob::armor_slot_index(*slot).is_none_or(|idx| (a.natural_broken & (1 << idx)) == 0)
            })
            .map(|(slot, item)| (*slot, Slot::from(item)))
            .collect();
        if let Some(name) = e.custom_name_clone() {
            // Optional text uses a presence byte followed by one unnamed NBT value.
            buf.extend([2, MetaDataType::OptionalTextComponent as u8, 1]);
            buf.extend(name.encode());
        }
        if let Some(data) = e.item_traits.get() {
            use pumpkin_protocol::codec::var_int::VarInt;
            if data.glowing {
                let flags = 64i8 | i8::from(e.on_fire.load(std::sync::atomic::Ordering::Relaxed));
                meta(&mut buf, 0, MetaDataType::Byte, flags);
            }
            for (index, enabled) in [(3, data.visible), (4, data.silent), (5, data.no_gravity)] {
                if enabled {
                    meta(&mut buf, index, MetaDataType::Boolean, true);
                }
            }
            meta(
                &mut buf,
                9,
                MetaDataType::Float,
                self.living_entity.health.load(),
            );
            if data.no_ai {
                meta(&mut buf, 15, MetaDataType::Byte, 1i8);
            }
            if data.baby {
                meta(&mut buf, 16, MetaDataType::Boolean, true);
            }
            if data.bucket {
                meta(
                    &mut buf,
                    if n == "axolotl" { 19 } else { 16 },
                    MetaDataType::Boolean,
                    true,
                );
            }
            if let Some(v) = data.variant {
                meta(
                    &mut buf,
                    match n {
                        "horse" => 18,
                        "parrot" => 19,
                        _ => 17,
                    },
                    if n == "frog" {
                        MetaDataType::FrogVariant
                    } else {
                        MetaDataType::Integer
                    },
                    VarInt(v),
                );
            }
        }
        if a.age < 0 && n != "tadpole" {
            meta(&mut buf, 16, MetaDataType::Boolean, true);
        }
        let variant = self
            .special
            .variant
            .load(std::sync::atomic::Ordering::Relaxed);
        if n == "allay" && variant {
            meta(&mut buf, 16, MetaDataType::Boolean, true);
        }
        if n == "sniffer" && variant {
            meta(
                &mut buf,
                17,
                MetaDataType::SnifferState,
                pumpkin_protocol::codec::var_int::VarInt(5),
            );
        }
        if n == "creeper" && variant {
            meta(&mut buf, 17, MetaDataType::Boolean, true);
        }
        if n == "mooshroom" && variant {
            meta(&mut buf, 17, MetaDataType::String, "brown");
        }
        if n == "slime" && variant {
            meta(
                &mut buf,
                16,
                MetaDataType::Integer,
                pumpkin_protocol::codec::var_int::VarInt(2),
            );
        }
        if matches!(n, "allay" | "piglin")
            && let Some(item) = &a.gear[0]
        {
            equipment.push((
                if n == "allay" {
                    EquipmentSlot::MainHand
                } else {
                    EquipmentSlot::OffHand
                },
                Slot::from(item),
            ));
        }
        if n == "shulker" {
            use std::sync::atomic::Ordering::Relaxed;
            meta(
                &mut buf,
                16,
                MetaDataType::Facing,
                pumpkin_protocol::codec::var_int::VarInt(self.shell.face.load(Relaxed) as i32),
            );
            meta(
                &mut buf,
                17,
                MetaDataType::Byte,
                if self.shell.open.load(Relaxed) {
                    100i8
                } else {
                    0
                },
            );
        } else if horse(n) {
            meta(
                &mut buf,
                17,
                MetaDataType::Byte,
                (if a.owner.is_some() { 2i8 } else { 0 }) | if a.saddle { 4 } else { 0 },
            );
            if a.chest {
                meta(&mut buf, 18, MetaDataType::Boolean, true);
            }
            if let Some(armor) = &self.ride.lock().await.armor {
                equipment.push((EquipmentSlot::Body, Slot::from(armor)));
            }
        } else if super::animals::llama(n) {
            meta(
                &mut buf,
                17,
                MetaDataType::Byte,
                if a.owner.is_some() { 2i8 } else { 0 },
            );
            if a.chest {
                meta(&mut buf, 18, MetaDataType::Boolean, true);
            }
            meta(
                &mut buf,
                19,
                MetaDataType::Integer,
                pumpkin_protocol::codec::var_int::VarInt(i32::from(super::animals::llama_columns(
                    e,
                ))),
            );
            if let Some(carpet) = &self.ride.lock().await.armor {
                equipment.push((EquipmentSlot::Body, Slot::from(carpet)));
            }
        } else if n == "pig" && a.saddle {
            meta(&mut buf, 17, MetaDataType::Boolean, true);
        } else if n == "strider" && a.saddle {
            meta(&mut buf, 19, MetaDataType::Boolean, true);
        } else if n == "painting" {
            meta(
                &mut buf,
                8,
                MetaDataType::PaintingVariant,
                pumpkin_protocol::codec::var_int::VarInt(a.rotation + 1),
            );
        } else if super::animals::frame(n) {
            meta(
                &mut buf,
                8,
                MetaDataType::ItemStack,
                Slot::from(a.gear[0].as_ref()),
            );
            meta(
                &mut buf,
                9,
                MetaDataType::Integer,
                pumpkin_protocol::codec::var_int::VarInt(a.rotation),
            );
        } else if n == "armor_stand" {
            let slots = [
                EquipmentSlot::MainHand,
                EquipmentSlot::OffHand,
                EquipmentSlot::Feet,
                EquipmentSlot::Legs,
                EquipmentSlot::Chest,
                EquipmentSlot::Head,
            ];
            for (slot, stack) in slots.into_iter().zip(&a.gear) {
                if let Some(stack) = stack {
                    equipment.push((slot, Slot::from(stack)));
                }
            }
        } else if n == "bee" && (a.nectar || a.stung_ticks > 0 || a.angry_at.is_some()) {
            let flags = (if a.nectar { 8i8 } else { 0 }) | (if a.stung_ticks > 0 { 4 } else { 0 });
            meta(&mut buf, 17, MetaDataType::Byte, flags);
            if let Some((_, ticks)) = a.angry_at {
                meta(
                    &mut buf,
                    18,
                    MetaDataType::Integer,
                    pumpkin_protocol::codec::var_int::VarInt(i32::from(ticks)),
                );
            }
        } else if n == "sheep" && (a.sheared > 0 || e.wool_color() != 0) {
            meta(
                &mut buf,
                17,
                MetaDataType::Byte,
                e.wool_color() | if a.sheared > 0 { 16 } else { 0 },
            );
        } else if matches!(n, "wolf" | "cat" | "parrot")
            && let Some(id) = a.owner
        {
            meta(
                &mut buf,
                17,
                MetaDataType::Byte,
                if a.sit { 5i8 } else { 4i8 },
            );
            meta(
                &mut buf,
                18,
                MetaDataType::OptionalUuid,
                Some(*id.as_bytes()),
            );
        }
        if mob::accepts_armor(n) {
            for slot in [
                EquipmentSlot::Feet,
                EquipmentSlot::Legs,
                EquipmentSlot::Chest,
                EquipmentSlot::Head,
            ] {
                if let Some(stack) = &a.gear[slot as usize] {
                    equipment.push((slot, Slot::from(stack)));
                }
            }
        }
        if n == "wolf"
            && let Some(stack) = &a.gear[4]
        {
            equipment.push((EquipmentSlot::Body, Slot::from(stack)));
        }
        drop(a);
        if n == "command_block_minecart"
            && let Some((cmd, _)) = e
                .world
                .read()
                .await
                .admin
                .read()
                .await
                .command_minecarts
                .get(&e.entity_uuid)
                .cloned()
            && !cmd.is_empty()
        {
            meta(&mut buf, 14, MetaDataType::String, cmd.as_str());
        }
        if !buf.is_empty() {
            buf.push(255);
            p.client
                .enqueue_packet(&CSetEntityMetadata::new(e.entity_id.into(), buf))
                .await;
        }
        if !equipment.is_empty() {
            p.client
                .enqueue_packet(&CSetEquipment::new(e.entity_id.into(), equipment))
                .await;
        }
    }
}
