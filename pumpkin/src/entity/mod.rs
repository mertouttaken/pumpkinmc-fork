use crate::server::Server;
use async_trait::async_trait;
use bytes::BufMut;
use core::f32;
use crossbeam::atomic::AtomicCell;
use living::LivingEntity;
use player::Player;
use pumpkin_data::{
    damage::DamageType,
    entity::{EntityPose, EntityType},
    sound::{Sound, SoundCategory},
};
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_protocol::{
    client::play::{
        CEntityVelocity, CHeadRot, CSetEntityMetadata, CSpawnEntity, CTeleportEntity,
        CUpdateEntityRot, MetaDataType, Metadata,
    },
    codec::var_int::VarInt,
    ser::serializer::Serializer,
};
use pumpkin_util::math::{
    boundingbox::{BoundingBox, EntityDimensions},
    get_section_cord,
    position::BlockPos,
    vector2::Vector2,
    vector3::Vector3,
    wrap_degrees,
};
use serde::Serialize;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicI32, Ordering},
};
use tokio::sync::RwLock;

use crate::world::World;

pub mod ai;
pub mod effect;
pub mod enchanting;
pub mod potions;

pub(crate) mod components;
pub mod experience_orb;
pub mod falling_block;
pub mod hunger;
pub mod item;
pub mod living;
pub mod mob;
pub mod player;
pub mod projectile;
pub(crate) mod sync;
pub mod tnt;
pub mod tracker;
pub mod use_item;

mod combat;

pub type EntityId = i32;

pub mod animals;
pub mod fishing;
pub mod maps;
pub(crate) mod persistence;
pub mod riding;
pub mod shots;
mod shulker;
pub(crate) mod special;
pub mod survival;
#[async_trait]
pub trait EntityBase: Send + Sync {
    fn dropped_item(&self) -> Option<&item::ItemEntity> {
        None
    }
    fn exp_orb(&self) -> Option<&experience_orb::ExperienceOrbEntity> {
        None
    }

    fn mob(&self) -> Option<&mob::MobEntity> {
        None
    }
    fn orb_packet(&self) -> Option<pumpkin_protocol::client::play::CSpawnExperienceOrb> {
        None
    }

    /// Gets Called every tick
    async fn tick(&self, server: &Server) {
        if let Some(living) = self.get_living_entity() {
            living.tick(server).await;
        } else {
            self.get_entity().tick(server).await;
        }
    }

    /// Returns if damage was successful or not
    async fn damage(&self, amount: f32, damage_type: DamageType) -> bool {
        if let Some(living) = self.get_living_entity() {
            living.damage(amount, damage_type).await
        } else {
            self.get_entity().damage(amount, damage_type).await
        }
    }

    /// Called when a player collides with a entity
    async fn on_player_collision(&self, _player: Arc<Player>) {}
    fn get_entity(&self) -> &Entity;
    fn get_living_entity(&self) -> Option<&LivingEntity>;
}

// Entity link packets reserve holder ID zero for detach.
static CURRENT_ID: AtomicI32 = AtomicI32::new(1);

/// Represents a non-living Entity (e.g. Item, Egg, Snowball...)
pub struct Entity {
    tracker: tracker::Tracker,
    /// A unique identifier for the entity
    pub spawn_data: AtomicI32,
    pub(crate) villager_origin: std::sync::OnceLock<mob::villager::VillagerBiome>,
    pub(crate) item_traits: std::sync::OnceLock<Box<mob::spawn_data::SpawnTraits>>,
    pub(crate) custom_name: std::sync::RwLock<Option<mob::spawn_data::SpawnName>>,
    pub(crate) has_custom_name: AtomicBool,
    pub(crate) persistent: AtomicBool,
    pub(crate) leash: tokio::sync::Mutex<Option<(i32, bool)>>,
    pub(crate) has_leash: AtomicBool,
    pub entity_id: EntityId,
    /// A persistent, unique identifier for the entity
    pub entity_uuid: uuid::Uuid,
    /// The type of entity (e.g., player, zombie, item)
    pub entity_type: EntityType,
    /// The world in which the entity exists.
    pub world: Arc<RwLock<Arc<World>>>,
    /// The entity's current position in the world
    pub pos: AtomicCell<Vector3<f64>>,
    /// The entity's position rounded to the nearest block coordinates
    pub block_pos: AtomicCell<BlockPos>,
    /// The chunk coordinates of the entity's current position
    pub chunk_pos: AtomicCell<Vector2<i32>>,
    /// Indicates whether the entity is sneaking
    pub sneaking: AtomicBool,
    /// Indicates whether the entity is sprinting
    pub sprinting: AtomicBool,
    /// Indicates whether the entity is flying due to a fall
    pub fall_flying: AtomicBool,
    /// Indicates whether the entity is currently visually on fire
    pub on_fire: AtomicBool,
    effect_flags: std::sync::atomic::AtomicI8,
    /// The entity's current velocity vector, aka knockback
    pub velocity: AtomicCell<Vector3<f64>>,
    /// Indicates whether the entity is on the ground (may not always be accurate).
    pub horizontal_collision: AtomicBool,
    pub on_ground: AtomicBool,
    /// The entity's yaw rotation (horizontal rotation) ← →
    pub yaw: AtomicCell<f32>,
    /// The entity's head yaw rotation (horizontal rotation of the head)
    pub head_yaw: AtomicCell<f32>,
    /// The entity's pitch rotation (vertical rotation) ↑ ↓
    pub pitch: AtomicCell<f32>,
    /// The height of the entity's eyes from the ground.
    pub standing_eye_height: f32,
    /// The entity's current pose (e.g., standing, sitting, swimming).
    pub pose: AtomicCell<EntityPose>,
    /// The bounding box of an entity (hitbox)
    pub bounding_box: AtomicCell<BoundingBox>,
    ///The size (width and height) of the bounding box
    pub bounding_box_size: AtomicCell<EntityDimensions>,
    /// Whether this entity is invulnerable to all damage
    pub invulnerable: AtomicBool,
    /// List of damage types this entity is immune to
    pub damage_immunities: Vec<DamageType>,
}

impl Entity {
    pub fn new(
        entity_uuid: uuid::Uuid,
        world: Arc<World>,
        position: Vector3<f64>,
        entity_type: EntityType,
        invulnerable: bool,
    ) -> Self {
        let floor_x = position.x.floor() as i32;
        let floor_y = position.y.floor() as i32;
        let floor_z = position.z.floor() as i32;

        let bounding_box_size = EntityDimensions {
            width: entity_type.dimension[0],
            height: entity_type.dimension[1],
        };

        Self {
            tracker: Default::default(),
            spawn_data: AtomicI32::new(0),
            villager_origin: Default::default(),
            item_traits: Default::default(),
            custom_name: std::sync::RwLock::new(None),
            has_custom_name: AtomicBool::new(false),
            persistent: AtomicBool::new(false),
            leash: Default::default(),
            has_leash: AtomicBool::new(false),
            entity_id: CURRENT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            entity_uuid,
            entity_type,
            horizontal_collision: AtomicBool::new(false),
            on_ground: AtomicBool::new(false),
            pos: AtomicCell::new(position),
            block_pos: AtomicCell::new(BlockPos(Vector3::new(floor_x, floor_y, floor_z))),
            chunk_pos: AtomicCell::new(Vector2::new(floor_x >> 4, floor_z >> 4)),
            sneaking: AtomicBool::new(false),
            world: Arc::new(RwLock::new(world)),
            sprinting: AtomicBool::new(false),
            fall_flying: AtomicBool::new(false),
            on_fire: AtomicBool::new(false),
            effect_flags: std::sync::atomic::AtomicI8::new(0),
            yaw: AtomicCell::new(0.0),
            head_yaw: AtomicCell::new(0.0),
            pitch: AtomicCell::new(0.0),
            velocity: AtomicCell::new(Vector3::new(0.0, 0.0, 0.0)),
            standing_eye_height: entity_type.eye_height,
            pose: AtomicCell::new(EntityPose::Standing),
            bounding_box: AtomicCell::new(BoundingBox::new_from_pos(
                position.x,
                position.y,
                position.z,
                &bounding_box_size,
            )),
            bounding_box_size: AtomicCell::new(bounding_box_size),
            invulnerable: AtomicBool::new(invulnerable),
            damage_immunities: Vec::new(),
        }
    }

    pub async fn set_velocity(&self, velocity: Vector3<f64>) {
        self.velocity.store(velocity);
        self.tracked_self(&CEntityVelocity::new(self.entity_id.into(), velocity))
            .await;
    }

    /// Updates the entity's position, block position, and chunk position.
    ///
    /// This function calculates the new position, block position, and chunk position based on the provided coordinates. If any of these values change, the corresponding fields are updated.
    pub fn set_pos(&self, new_position: Vector3<f64>) {
        let pos = self.pos.load();
        if pos != new_position {
            self.pos.store(new_position);
            self.bounding_box.store(BoundingBox::new_from_pos(
                new_position.x,
                new_position.y,
                new_position.z,
                &self.bounding_box_size.load(),
            ));

            let floor_x = new_position.x.floor() as i32;
            let floor_y = new_position.y.floor() as i32;
            let floor_z = new_position.z.floor() as i32;

            let block_pos = self.block_pos.load();
            let block_pos_vec = block_pos.0;
            if floor_x != block_pos_vec.x
                || floor_y != block_pos_vec.y
                || floor_z != block_pos_vec.z
            {
                let new_block_pos = Vector3::new(floor_x, floor_y, floor_z);
                self.block_pos.store(BlockPos(new_block_pos));

                let chunk_pos = self.chunk_pos.load();
                if get_section_cord(floor_x) != chunk_pos.x
                    || get_section_cord(floor_z) != chunk_pos.z
                {
                    self.chunk_pos.store(Vector2::new(
                        get_section_cord(new_block_pos.x),
                        get_section_cord(new_block_pos.z),
                    ));
                }
            }
        }
    }

    /// Returns entity rotation as vector
    pub fn rotation(&self) -> Vector3<f32> {
        // Convert degrees to radians if necessary
        let yaw_rad = self.yaw.load().to_radians();
        let pitch_rad = self.pitch.load().to_radians();

        Vector3::new(
            yaw_rad.cos() * pitch_rad.cos(),
            pitch_rad.sin(),
            yaw_rad.sin() * pitch_rad.cos(),
        )
        .normalize()
    }

    /// Changes this entity's pitch and yaw to look at target
    pub async fn look_at(&self, target: Vector3<f64>) {
        let position = self.pos.load();
        let delta = target.sub(&position);
        let root = delta.x.hypot(delta.z);
        let pitch = wrap_degrees(-delta.y.atan2(root) as f32 * 180.0 / f32::consts::PI);
        let yaw = wrap_degrees((delta.z.atan2(delta.x) as f32 * 180.0 / f32::consts::PI) - 90.0);
        self.pitch.store(pitch);
        self.yaw.store(yaw);

        // Broadcast the update packet.
        // TODO: Do caching to only send the packet when needed.
        if self.entity_type != EntityType::PLAYER && !self.has_viewers() {
            return;
        }
        let yaw = (yaw * 256.0 / 360.0).rem_euclid(256.0);
        let pitch = (pitch * 256.0 / 360.0).rem_euclid(256.0);
        self.tracked_self(&CUpdateEntityRot::new(
            self.entity_id.into(),
            yaw as u8,
            pitch as u8,
            self.on_ground.load(std::sync::atomic::Ordering::Relaxed),
        ))
        .await;
        self.tracked_self(&CHeadRot::new(self.entity_id.into(), yaw as u8))
            .await;
    }

    pub async fn teleport(&self, position: Vector3<f64>, yaw: f32, pitch: f32) {
        self.sync_motion(position, Vector3::new(0., 0., 0.), yaw, pitch)
            .await;
    }
    pub async fn sync_motion(
        &self,
        position: Vector3<f64>,
        delta: Vector3<f64>,
        yaw: f32,
        pitch: f32,
    ) {
        if self.entity_type == EntityType::PLAYER || self.has_viewers() {
            self.tracked_self(&CTeleportEntity::new(
                self.entity_id.into(),
                position,
                delta,
                yaw,
                pitch,
                // TODO
                &[],
                self.on_ground.load(std::sync::atomic::Ordering::SeqCst),
            ))
            .await;
        }
        self.set_pos(position);
        self.set_rotation(yaw, pitch);
    }

    /// Sets the `Entity` yaw & pitch rotation
    pub fn set_rotation(&self, yaw: f32, pitch: f32) {
        // TODO
        self.yaw.store(yaw);
        self.pitch.store(pitch.clamp(-90.0, 90.0) % 360.0);
    }

    /// Removes the `Entity` from their current `World`
    pub async fn remove(&self) {
        self.world.read().await.remove_entity(self).await;
    }

    pub fn create_spawn_packet(&self) -> CSpawnEntity {
        let entity_loc = self.pos.load();
        let entity_vel = self.velocity.load();
        CSpawnEntity::new(
            VarInt(self.entity_id),
            self.entity_uuid,
            VarInt(i32::from(self.entity_type.id)),
            entity_loc,
            self.pitch.load(),
            self.yaw.load(),
            self.head_yaw.load(), // todo: head_yaw and yaw are swapped, find out why
            self.spawn_data.load(Ordering::Relaxed).into(),
            entity_vel,
        )
    }
    pub fn width(&self) -> f32 {
        self.bounding_box_size.load().width
    }

    pub fn height(&self) -> f32 {
        self.bounding_box_size.load().height
    }

    /// Applies knockback to the entity, following vanilla Minecraft's mechanics.
    ///
    /// This function calculates the entity's new velocity based on the specified knockback strength and direction.
    pub fn knockback(&self, strength: f64, x: f64, z: f64) {
        // This has some vanilla magic
        let mut x = x;
        let mut z = z;
        while x.mul_add(x, z * z) < 1.0E-5 {
            x = (rand::random::<f64>() - rand::random::<f64>()) * 0.01;
            z = (rand::random::<f64>() - rand::random::<f64>()) * 0.01;
        }

        let var8 = Vector3::new(x, 0.0, z).normalize() * strength;
        let velocity = self.velocity.load();
        self.velocity.store(Vector3::new(
            velocity.x / 2.0 - var8.x,
            if self.on_ground.load(std::sync::atomic::Ordering::Relaxed) {
                (velocity.y / 2.0 + strength).min(0.4)
            } else {
                velocity.y
            },
            velocity.z / 2.0 - var8.z,
        ));
    }

    pub async fn set_sneaking(&self, sneaking: bool) {
        assert!(self.sneaking.load(std::sync::atomic::Ordering::Relaxed) != sneaking);
        self.sneaking
            .store(sneaking, std::sync::atomic::Ordering::Relaxed);
        self.set_flag(Flag::Sneaking, sneaking).await;
        if sneaking {
            self.set_pose(EntityPose::Crouching).await;
        } else {
            self.set_pose(EntityPose::Standing).await;
        }
    }

    pub async fn set_sprinting(&self, sprinting: bool) {
        assert!(self.sprinting.load(std::sync::atomic::Ordering::Relaxed) != sprinting);
        self.sprinting
            .store(sprinting, std::sync::atomic::Ordering::Relaxed);
        self.set_flag(Flag::Sprinting, sprinting).await;
    }

    pub fn check_fall_flying(&self) -> bool {
        !self.on_ground.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub async fn set_fall_flying(&self, fall_flying: bool) {
        self.fall_flying
            .store(fall_flying, std::sync::atomic::Ordering::Relaxed);
        self.set_flag(Flag::FallFlying, fall_flying).await;
    }

    pub async fn set_on_fire(&self, on_fire: bool) {
        self.on_fire
            .store(on_fire, std::sync::atomic::Ordering::Relaxed);
        self.set_flag(Flag::OnFire, on_fire).await;
    }

    pub(crate) fn visual_flags(&self) -> i8 {
        self.effect_flags.load(Ordering::Relaxed)
            | i8::from(self.on_fire.load(Ordering::Relaxed))
            | i8::from(self.sneaking.load(Ordering::Relaxed)) << 1
            | i8::from(self.sprinting.load(Ordering::Relaxed)) << 3
            | i8::from(self.item_traits.get().is_some_and(|d| d.glowing)) << 6
            | i8::from(self.fall_flying.load(Ordering::Relaxed)) << 7
    }

    pub(crate) fn invisible(&self) -> bool {
        self.effect_flags.load(Ordering::Relaxed) & 0x20 != 0
    }

    async fn set_flag(&self, flag: Flag, value: bool) {
        let index = flag as u8;
        let mut b = self.visual_flags();
        if value {
            b |= 1 << index;
        } else {
            b &= !(1 << index);
        }
        self.send_meta_data(&[Metadata::new(0, MetaDataType::Byte, b)])
            .await;
    }

    /// Plays sound at this entity's position with the entity's sound category
    pub async fn play_sound(&self, sound: Sound) {
        if self.item_traits.get().is_some_and(|d| d.silent) {
            return;
        }
        let category = if self.entity_type == EntityType::PLAYER {
            SoundCategory::Players
        } else {
            if !self.has_viewers() {
                return;
            }
            SoundCategory::Neutral
        };
        self.tracked_self(&pumpkin_protocol::client::play::CEntitySoundEffect::new(
            pumpkin_protocol::IdOr::Id(sound as u32),
            category,
            self.entity_id.into(),
            1.,
            1.,
            rand::random(),
        ))
        .await;
    }

    pub async fn send_meta_data<T>(&self, meta: &[Metadata<T>])
    where
        T: Serialize,
    {
        if let [single] = meta {
            let mut buf = Vec::with_capacity(16);
            let mut serializer = Serializer::new(&mut buf);
            single.serialize(&mut serializer).unwrap();
            self.remember(&buf);
            if self.entity_type != EntityType::PLAYER && !self.has_viewers() {
                return;
            }
            buf.put_u8(255);
            self.tracked_self(&CSetEntityMetadata::new(self.entity_id.into(), buf))
                .await;
            return;
        }
        let mut buf = Vec::new();
        let mut serializer_buf = Vec::new();
        for meta in meta {
            serializer_buf.clear();
            let mut serializer = Serializer::new(&mut serializer_buf);
            meta.serialize(&mut serializer).unwrap();
            self.remember(&serializer_buf);
            buf.extend_from_slice(&serializer_buf);
        }
        if self.entity_type != EntityType::PLAYER && !self.has_viewers() {
            return;
        }
        buf.put_u8(255);
        self.tracked_self(&CSetEntityMetadata::new(self.entity_id.into(), buf))
            .await;
    }

    #[inline]
    pub(crate) fn has_custom_name(&self) -> bool {
        self.has_custom_name
            .load(std::sync::atomic::Ordering::Acquire)
    }

    pub(crate) fn custom_name_clone(&self) -> Option<mob::spawn_data::SpawnName> {
        if !self.has_custom_name() {
            return None;
        }
        self.custom_name
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub(crate) fn set_custom_name(&self, name: mob::spawn_data::SpawnName, persist: bool) {
        *self.custom_name.write().unwrap_or_else(|e| e.into_inner()) = Some(name);
        self.has_custom_name
            .store(true, std::sync::atomic::Ordering::Release);
        if persist {
            self.persistent
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    pub(crate) async fn send_custom_name(&self, encoded: &[u8]) {
        let mut entry = Vec::with_capacity(encoded.len() + 4);
        entry.extend_from_slice(&[2, MetaDataType::OptionalTextComponent as u8, 1]);
        entry.extend_from_slice(encoded);
        self.remember(&entry);
        if self.entity_type != EntityType::PLAYER && !self.has_viewers() {
            return;
        }
        entry.push(255);
        self.tracked_self(&CSetEntityMetadata::new(self.entity_id.into(), entry))
            .await;
    }

    pub async fn set_pose(&self, pose: EntityPose) {
        self.pose.store(pose);
        let pose = pose as i32;
        self.send_meta_data(&[Metadata::new(6, MetaDataType::EntityPose, VarInt(pose))])
            .await;
    }

    pub fn is_invulnerable_to(&self, damage_type: &DamageType) -> bool {
        self.invulnerable.load(std::sync::atomic::Ordering::Relaxed)
            || self.damage_immunities.contains(damage_type)
    }

    async fn tick_move(&self) {
        // Ground movement consumes impulses in the walking solver.
        if self.entity_type == EntityType::SHULKER || mob::walks(self.entity_type) {
            return;
        }
        let velocity = self.velocity.load();
        if velocity.x == 0. && velocity.y == 0. && velocity.z == 0. {
            return;
        }
        // Player positions arrive separately in movement packets.
        let damp = |v: f64| if v.abs() < 0.003 { 0. } else { v * 0.8 };
        if self.entity_type == EntityType::PLAYER {
            self.velocity.store(Vector3::new(
                damp(velocity.x),
                damp(velocity.y),
                damp(velocity.z),
            ));
            return;
        }
        // The navigator may be disabled or idle. Resolve knockback independently,
        // against loaded chunks only, without allowing a step up onto an obstacle.
        let world = self.world.read().await.clone();
        let start = self.pos.load();
        let motion = Vector3::new(
            velocity.x.clamp(-1., 1.),
            velocity.y.clamp(-3.92, 3.92),
            velocity.z.clamp(-1., 1.),
        );
        let Some((pos, _, vy)) = ai::path::resolve_loaded(&world, self, start, motion, false).await
        else {
            self.velocity.store(Vector3::new(0., 0., 0.));
            return;
        };
        let next = Vector3::new(damp(pos.x - start.x), damp(vy), damp(pos.z - start.z));
        self.velocity.store(next);
        self.sync_motion(pos, next, self.yaw.load(), self.pitch.load())
            .await;
    }
}

#[async_trait]
impl EntityBase for Entity {
    async fn damage(&self, _amount: f32, _damage_type: DamageType) -> bool {
        false
    }

    async fn tick(&self, _: &Server) {
        self.tick_move().await;
    }

    fn get_entity(&self) -> &Entity {
        self
    }

    fn get_living_entity(&self) -> Option<&LivingEntity> {
        None
    }
}

#[async_trait]
impl NBTStorage for Entity {
    async fn write_nbt(&self, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        let position = self.pos.load();
        nbt.put(
            "Pos",
            NbtTag::List(
                vec![position.x.into(), position.y.into(), position.z.into()].into_boxed_slice(),
            ),
        );
        let velocity = self.velocity.load();
        nbt.put(
            "Motion",
            NbtTag::List(
                vec![velocity.x.into(), velocity.y.into(), velocity.z.into()].into_boxed_slice(),
            ),
        );
        nbt.put(
            "Rotation",
            NbtTag::List(vec![self.yaw.load().into(), self.pitch.load().into()].into_boxed_slice()),
        );
        nbt.put_bool("OnGround", self.on_ground.load(Ordering::Relaxed));

        // todo more...
    }

    async fn read_nbt(&mut self, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        if let Some(position) = nbt.get_list("Pos") {
            let x = position
                .first()
                .and_then(|v| v.extract_double())
                .unwrap_or(0.0);
            let y = position
                .get(1)
                .and_then(|v| v.extract_double())
                .unwrap_or(0.0);
            let z = position
                .get(2)
                .and_then(|v| v.extract_double())
                .unwrap_or(0.0);
            self.set_pos(Vector3::new(x, y, z));
        }
        if let Some(velocity) = nbt.get_list("Motion") {
            let x = velocity
                .first()
                .and_then(|v| v.extract_double())
                .unwrap_or(0.0);
            let y = velocity
                .get(1)
                .and_then(|v| v.extract_double())
                .unwrap_or(0.0);
            let z = velocity
                .get(2)
                .and_then(|v| v.extract_double())
                .unwrap_or(0.0);
            self.velocity.store(Vector3::new(x, y, z));
        }
        if let Some(rotation) = nbt.get_list("Rotation") {
            let yaw = rotation
                .first()
                .and_then(|v| v.extract_float())
                .unwrap_or(0.0);
            let pitch = rotation
                .get(1)
                .and_then(|v| v.extract_float())
                .unwrap_or(0.0);
            self.set_rotation(yaw, pitch);
        }
        self.on_ground
            .store(nbt.get_bool("OnGround").unwrap_or(false), Ordering::Relaxed);
        // todo more...
    }
}

#[async_trait]
pub trait NBTStorage: Send + Sync {
    async fn write_nbt(&self, nbt: &mut NbtCompound);

    async fn read_nbt(&mut self, nbt: &mut NbtCompound);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Represents various entity flags that are sent in entity metadata.
///
/// These flags are used by the client to modify the rendering of entities based on their current state.
///
/// **Purpose:**
///
/// This enum provides a more type-safe and readable way to represent entity flags compared to using raw integer values.
pub enum Flag {
    /// Indicates if the entity is on fire.
    OnFire = 0,
    /// Indicates if the entity is sneaking.
    Sneaking = 1,
    /// Indicates if the entity is sprinting.
    Sprinting = 3,
    /// Indicates if the entity is swimming.
    Swimming = 4,
    /// Indicates if the entity is invisible.
    Invisible = 5,
    /// Indicates if the entity is glowing.
    Glowing = 6,
    /// Indicates if the entity is flying due to a fall.
    FallFlying = 7,
}
