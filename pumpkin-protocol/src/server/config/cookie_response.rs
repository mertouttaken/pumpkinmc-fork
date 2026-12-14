use std::io::Read;

use pumpkin_data::packet::serverbound::CONFIG_COOKIE_RESPONSE;
use pumpkin_macros::packet;

use crate::{
    ServerPacket,
    codec::identifier::Identifier,
    ser::{NetworkReadExt, ReadingError},
};

#[packet(CONFIG_COOKIE_RESPONSE)]
/// Response to a `CCookieRequest` (configuration) from the server.
/// The Notchian (vanilla) server only accepts responses of up to 5 KiB in size.
pub struct SConfigCookieResponse {
    pub key: Identifier,
    pub has_payload: bool,
    pub payload: Option<Box<[u8]>>, // 5120,
}

const MAX_COOKIE_LENGTH: usize = 5120;

impl ServerPacket for SConfigCookieResponse {
    fn read(read: impl Read) -> Result<Self, ReadingError> {
        let mut read = read;

        let key = read.get_identifier()?;
        let has_payload = match read.get_u8_be()? {
            0 => false,
            1 => true,
            _ => return Err(ReadingError::Message("Invalid cookie flag".into())),
        };

        if !has_payload {
            read.read_remaining_to_boxed_slice(0)?;
            return Ok(Self {
                key,
                has_payload,
                payload: None,
            });
        }

        let payload_length = read.get_var_int()?.0 as usize;
        if payload_length > MAX_COOKIE_LENGTH {
            return Err(ReadingError::TooLarge("SConfigCookieResponse".to_string()));
        }

        let payload = read.read_boxed_slice(payload_length)?;
        read.read_remaining_to_boxed_slice(0)?;
        Ok(Self {
            key,
            has_payload,
            payload: Some(payload),
        })
    }
}
