use crate::server::Server;
use async_trait::async_trait;
use pumpkin_data::damage::DamageType;
use pumpkin_macros::block_state;
use pumpkin_protocol::{
    client::play::{MetaDataType, Metadata},
    codec::var_int::VarInt,
};
use pumpkin_util::math::vector3::Vector3;
use std::sync::atomic::AtomicU32;

use super::{Entity, EntityBase, living::LivingEntity};

pub struct TNTEntity {
    entity: Entity,
    power: f32,
    fuse: AtomicU32,
}

impl TNTEntity {
    pub fn new(entity: Entity, power: f32, fuse: u32) -> Self {
        Self {
            entity,
            power,
            fuse: AtomicU32::new(fuse.max(1)),
        }
    }
    pub async fn send_meta_packet(&self) {
        // TODO: Yes, this is the wrong function, but we need to send this after spawning the entity.
        let pos: f64 = rand::random::<f64>() * 6.283_185_482_025_146_5;
        self.entity
            .set_velocity(Vector3::new(-pos.sin() * 0.02, 0.2, -pos.cos() * 0.02))
            .await;
        // We can merge multiple `Metadata`s into one meta packet.
        self.entity
            .send_meta_data(&[
                Metadata::new(
                    8,
                    MetaDataType::Integer,
                    VarInt(self.fuse.load(std::sync::atomic::Ordering::Relaxed) as i32),
                ),
                Metadata::new(
                    9,
                    MetaDataType::BlockState,
                    VarInt(i32::from(block_state!("tnt").state_id)),
                ),
            ])
            .await;
    }
}

#[async_trait]
impl EntityBase for TNTEntity {
    async fn tick(&self, server: &Server) {
        use std::sync::atomic::Ordering::Relaxed;
        let remaining = self.fuse.load(Relaxed);
        if remaining == 0
            || self
                .fuse
                .compare_exchange(remaining, remaining - 1, Relaxed, Relaxed)
                .is_err()
        {
            return;
        }
        if remaining == 1 {
            self.entity.remove().await;
            if crate::plugin::emit(crate::plugin::gameplay::PreEntityExplodeEvent {
                entity_id: self.entity.entity_id,
                position: self.entity.pos.load(),
                power: self.power,
                cancelled: false,
            })
            .await
            .cancelled
            {
                return;
            }
            self.entity
                .world
                .read()
                .await
                .explode(server, self.entity.pos.load(), self.power)
                .await;
        }
    }
    async fn damage(&self, _amount: f32, _damage_type: DamageType) -> bool {
        false
    }

    fn get_entity(&self) -> &Entity {
        &self.entity
    }

    fn get_living_entity(&self) -> Option<&LivingEntity> {
        None
    }
}
