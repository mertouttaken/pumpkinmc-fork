use crate::VarInt;
use pumpkin_data::packet::clientbound::{CONFIG_CUSTOM_REPORT_DETAILS, CONFIG_RESOURCE_PACK_POP};
use pumpkin_macros::packet;

#[derive(serde::Serialize)]
#[packet(CONFIG_CUSTOM_REPORT_DETAILS)]
pub struct CReportDetails<'a> {
    pub count: VarInt,
    pub entries: &'a [(String, String)],
}

#[derive(serde::Serialize)]
#[packet(CONFIG_RESOURCE_PACK_POP)]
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
