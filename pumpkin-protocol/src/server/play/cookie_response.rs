use std::io::Read;

use crate::{
    ServerPacket,
    codec::identifier::Identifier,
    ser::{NetworkReadExt, ReadingError},
};
use pumpkin_data::packet::serverbound::PLAY_COOKIE_RESPONSE;
use pumpkin_macros::packet;

#[packet(PLAY_COOKIE_RESPONSE)]
/// Response to a `CCookieRequest` (play) from the server.
/// The Notchian (vanilla) server only accepts responses of up to 5 KiB in size.
pub struct SCookieResponse {
    pub key: Identifier,
    pub payload: Option<Box<[u8]>>, // 5120,
}

const MAX_COOKIE_LENGTH: usize = 5120;

impl ServerPacket for SCookieResponse {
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
            return Ok(Self { key, payload: None });
        }

        let payload_length = read.get_var_int()?.0 as usize;
        if payload_length > MAX_COOKIE_LENGTH {
            return Err(ReadingError::TooLarge("SCookieResponse".to_string()));
        }

        let payload = read.read_boxed_slice(payload_length)?;
        read.read_remaining_to_boxed_slice(0)?;

        Ok(Self {
            key,
            payload: Some(payload),
        })
    }
}
