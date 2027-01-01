use std::io::Read;

use pumpkin_data::packet::serverbound::LOGIN_KEY;
use pumpkin_macros::packet;

use crate::{
    ServerPacket,
    ser::{NetworkReadExt, ReadingError},
};

#[packet(LOGIN_KEY)]
pub struct SEncryptionResponse {
    pub shared_secret: Box<[u8]>,
    pub verify_token: Box<[u8]>,
}

const MAX_ENCRYPTED_FIELD_LEN: usize = 512;

fn read_encrypted_field(read: &mut impl Read, name: &str) -> Result<Box<[u8]>, ReadingError> {
    let len = usize::try_from(read.get_var_int()?.0)
        .map_err(|_| ReadingError::Message(format!("Negative {name} length")))?;
    if len > MAX_ENCRYPTED_FIELD_LEN {
        return Err(ReadingError::TooLarge(format!("{name} too large")));
    }
    read.read_boxed_slice(len)
}

impl ServerPacket for SEncryptionResponse {
    fn read(mut read: impl Read) -> Result<Self, ReadingError> {
        let shared_secret = read_encrypted_field(&mut read, "shared_secret")?;
        let verify_token = read_encrypted_field(&mut read, "verify_token")?;
        let mut trailing = [0u8; 1];
        if read
            .read(&mut trailing)
            .map_err(|err| ReadingError::Incomplete(err.to_string()))?
            != 0
        {
            return Err(ReadingError::Message(
                "Trailing bytes in encryption response".into(),
            ));
        }
        Ok(Self {
            shared_secret,
            verify_token,
        })
    }
}
