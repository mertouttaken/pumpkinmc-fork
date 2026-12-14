use std::io::Read;

use crate::{
    ServerPacket,
    codec::identifier::Identifier,
    ser::{NetworkReadExt, ReadingError},
};
use pumpkin_data::packet::serverbound::LOGIN_COOKIE_RESPONSE;
use pumpkin_macros::packet;

#[packet(LOGIN_COOKIE_RESPONSE)]
/// Response to a `CCookieRequest` (login) from the server.
/// The Notchian server only accepts responses of up to 5 kiB in size.
pub struct SLoginCookieResponse {
    pub key: Identifier,
    pub payload: Option<Box<[u8]>>, // 5120,
}

const MAX_COOKIE_LENGTH: usize = 5120;

impl ServerPacket for SLoginCookieResponse {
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

        let payload_length = read.get_var_int()?;
        let length = payload_length.0 as usize;
        if length > MAX_COOKIE_LENGTH {
            return Err(ReadingError::TooLarge("SLoginCookieResponse".to_string()));
        }

        let payload = read.read_boxed_slice(length)?;
        read.read_remaining_to_boxed_slice(0)?;

        Ok(Self {
            key,
            payload: Some(payload),
        })
    }
}
