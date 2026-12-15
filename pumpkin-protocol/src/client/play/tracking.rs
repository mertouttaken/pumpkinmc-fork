use crate::{ClientPacket, VarInt, ser::WritingError};
use pumpkin_data::packet::clientbound::*;
use pumpkin_macros::packet;
use serde::Serialize;

#[packet(PLAY_BUNDLE_DELIMITER)]
pub struct CBundleDelimiter;
impl ClientPacket for CBundleDelimiter {
    fn write_packet_data(&self, _: impl std::io::Write) -> Result<(), WritingError> {
        Ok(())
    }
}
#[packet(PLAY_PLAYER_COMBAT_ENTER)]
pub struct CCombatEnter;
impl ClientPacket for CCombatEnter {
    fn write_packet_data(&self, _: impl std::io::Write) -> Result<(), WritingError> {
        Ok(())
    }
}
#[derive(Serialize)]
#[packet(PLAY_PLAYER_COMBAT_END)]
pub struct CCombatEnd {
    pub duration: VarInt,
}

#[derive(Serialize)]
#[packet(PLAY_ENTITY_POSITION_SYNC)]
pub struct CPositionSync {
    pub id: VarInt,
    pub position: [f64; 3],
    pub motion: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub ground: bool,
}
#[derive(Serialize)]
#[packet(PLAY_MOVE_VEHICLE)]
pub struct CVehicleCorrection {
    pub position: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
}

#[derive(Serialize)]
#[packet(PLAY_MOVE_MINECART_ALONG_TRACK)]
pub struct CMinecartSteps {
    pub id: VarInt,
    pub count: VarInt,
    pub position: [f64; 3],
    pub motion: [f64; 3],
    pub yaw: u8,
    pub pitch: u8,
    pub weight: f32,
}
#[derive(Serialize)]
#[packet(PLAY_SET_CAMERA)]
pub struct CCamera {
    pub id: VarInt,
}
#[derive(Serialize)]
#[packet(PLAY_PLAYER_ROTATION)]
pub struct CPlayerRotation {
    pub yaw: f32,
    pub pitch: f32,
}
#[derive(Serialize)]
#[packet(PLAY_PLAYER_LOOK_AT)]
pub struct CLookAt {
    pub anchor: VarInt,
    pub target: [f64; 3],
    pub entity: Option<(VarInt, VarInt)>,
}
#[derive(Serialize)]
#[packet(PLAY_SET_ENTITY_LINK)]
pub struct CEntityLink {
    pub id: i32,
    pub holder: i32,
}
#[derive(Serialize)]
#[packet(PLAY_UPDATE_ATTRIBUTES)]
pub struct CAttributes<'a> {
    pub id: VarInt,
    pub count: VarInt,
    pub properties: &'a [(VarInt, f64, VarInt)],
}
#[derive(Serialize)]
#[packet(PLAY_PROJECTILE_POWER)]
pub struct CProjectilePower {
    pub id: VarInt,
    pub acceleration: f64,
}
