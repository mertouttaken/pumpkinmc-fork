use crate::ser::{NetworkReadExt, ReadingError};
use pumpkin_data::packet::serverbound::CONFIG_RESOURCE_PACK;
use pumpkin_macros::packet;

use crate::VarInt;

pub enum ResourcePackResponseResult {
    DownloadSuccess,
    DownloadFail,
    Downloaded,
    Accepted,
    Declined,
    InvalidUrl,
    ReloadFailed,
    Discarded,
    Unknown(i32),
}

#[packet(CONFIG_RESOURCE_PACK)]
pub struct SConfigResourcePack {
    pub uuid: uuid::Uuid,
    pub result: VarInt,
}

impl SConfigResourcePack {
    pub fn response_result(&self) -> ResourcePackResponseResult {
        match self.result.0 {
            0 => ResourcePackResponseResult::DownloadSuccess,
            1 => ResourcePackResponseResult::Declined,
            2 => ResourcePackResponseResult::DownloadFail,
            3 => ResourcePackResponseResult::Accepted,
            4 => ResourcePackResponseResult::Downloaded,
            5 => ResourcePackResponseResult::InvalidUrl,
            6 => ResourcePackResponseResult::ReloadFailed,
            7 => ResourcePackResponseResult::Discarded,
            x => ResourcePackResponseResult::Unknown(x),
        }
    }
}

impl crate::ServerPacket for SConfigResourcePack {
    fn read(mut read: impl std::io::Read) -> Result<Self, ReadingError> {
        let uuid = read.get_uuid()?;
        let result = read.get_var_int()?;
        read.read_remaining_to_boxed_slice(0)?;
        Ok(Self { uuid, result })
    }
}
