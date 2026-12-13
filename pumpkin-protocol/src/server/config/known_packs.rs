use crate::{
    ServerPacket,
    ser::{NetworkReadExt, ReadingError},
};
use pumpkin_data::packet::serverbound::CONFIG_SELECT_KNOWN_PACKS;
use pumpkin_macros::packet;
#[packet(CONFIG_SELECT_KNOWN_PACKS)]
pub struct SKnownPacks {
    pub core: bool,
}
impl ServerPacket for SKnownPacks {
    fn read(mut input: impl std::io::Read) -> Result<Self, ReadingError> {
        // Only the offered core pack, or an empty subset, is valid.
        let core = match input.get_var_int()?.0 {
            0 => false,
            1 => {
                if input.get_string_bounded(64)? != "minecraft"
                    || input.get_string_bounded(64)? != "core"
                    || input.get_string_bounded(64)? != "1.21.4"
                {
                    return Err(ReadingError::Message("Unadvertised data pack".into()));
                }
                true
            }
            _ => return Err(ReadingError::Message("Invalid known pack count".into())),
        };
        let mut trailing = [0];
        if input
            .read(&mut trailing)
            .map_err(|e| ReadingError::Message(e.to_string()))?
            != 0
        {
            return Err(ReadingError::Message("Unexpected known pack data".into()));
        }
        Ok(Self { core })
    }
}
