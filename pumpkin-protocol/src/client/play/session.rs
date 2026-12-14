use crate::VarInt;
use pumpkin_data::packet::clientbound::{PLAY_CUSTOM_REPORT_DETAILS, PLAY_RESOURCE_PACK_POP};
use pumpkin_macros::packet;

#[derive(serde::Serialize)]
#[packet(PLAY_CUSTOM_REPORT_DETAILS)]
pub struct CReportDetails<'a> {
    pub count: VarInt,
    pub entries: &'a [(String, String)],
}

#[derive(serde::Serialize)]
#[packet(PLAY_RESOURCE_PACK_POP)]
pub struct CRemoveResourcePack {
    #[serde(with = "optional_uuid")]
    pub id: Option<uuid::Uuid>,
}

mod optional_uuid {
    use serde::Serializer;
    pub fn serialize<S: Serializer>(
        id: &Option<uuid::Uuid>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match id {
            Some(value) => serializer.serialize_some(value.as_bytes()),
            None => serializer.serialize_none(),
        }
    }
}

use pumpkin_data::packet::clientbound::{PLAY_CUSTOM_PAYLOAD, PLAY_START_CONFIGURATION};

#[derive(serde::Serialize)]
#[packet(PLAY_CUSTOM_PAYLOAD)]
pub struct CPlayPayload<'a> {
    pub channel: &'a str,
    pub data: &'a [u8],
}

#[packet(PLAY_START_CONFIGURATION)]
pub struct CStartConfiguration;
impl crate::ClientPacket for CStartConfiguration {
    fn write_packet_data(&self, _: impl std::io::Write) -> Result<(), crate::ser::WritingError> {
        Ok(())
    }
}
use pumpkin_util::text::TextComponent;

use serde::Serialize;

use pumpkin_data::packet::clientbound::PLAY_RESOURCE_PACK_PUSH;

#[derive(Serialize)]
#[packet(PLAY_RESOURCE_PACK_PUSH)]
pub struct CPlayAddResourcePack<'a> {
    #[serde(with = "uuid::serde::compact")]
    uuid: &'a uuid::Uuid,
    url: &'a str,
    hash: &'a str, // max 40
    forced: bool,
    prompt_message: Option<TextComponent>,
}

impl<'a> CPlayAddResourcePack<'a> {
    pub fn new(
        uuid: &'a uuid::Uuid,
        url: &'a str,
        hash: &'a str,
        forced: bool,
        prompt_message: Option<TextComponent>,
    ) -> Self {
        Self {
            uuid,
            url,
            hash,
            forced,
            prompt_message,
        }
    }
}
