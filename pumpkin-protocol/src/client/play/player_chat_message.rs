use std::io::Write;

use pumpkin_data::packet::clientbound::PLAY_PLAYER_CHAT;
use pumpkin_macros::packet;
use pumpkin_util::text::TextComponent;

use crate::{
    ClientPacket, VarInt,
    codec::bit_set::BitSet,
    ser::{NetworkWriteExt, WritingError},
};

#[packet(PLAY_PLAYER_CHAT)]
pub struct CPlayerChatMessage {
    sender: uuid::Uuid,
    index: VarInt,
    message_signature: Option<Box<[u8]>>, // always 256 when Some
    message: String,
    timestamp: i64,
    salt: i64,
    previous_messages: Box<[PreviousMessage]>, // max 20
    unsigned_content: Option<TextComponent>,
    filter_type: FilterType,
    /// Registry ID + 1 (0 is reserved for inline chat type)
    chat_type: VarInt,
    sender_name: TextComponent,
    target_name: Option<TextComponent>,
}

impl CPlayerChatMessage {
    #[expect(clippy::too_many_arguments)]
    pub fn new(
        sender: uuid::Uuid,
        index: VarInt,
        message_signature: Option<Box<[u8]>>,
        message: String,
        timestamp: i64,
        salt: i64,
        previous_messages: Box<[PreviousMessage]>,
        unsigned_content: Option<TextComponent>,
        filter_type: FilterType,
        chat_type: VarInt,
        sender_name: TextComponent,
        target_name: Option<TextComponent>,
    ) -> Self {
        Self {
            sender,
            index,
            message_signature,
            message,
            timestamp,
            salt,
            previous_messages,
            unsigned_content,
            filter_type,
            chat_type,
            sender_name,
            target_name,
        }
    }
}

impl ClientPacket for CPlayerChatMessage {
    fn write_packet_data(&self, mut write: impl Write) -> Result<(), WritingError> {
        write.write_uuid(&self.sender)?;
        write.write_var_int(&self.index)?;
        write.write_option(&self.message_signature, |w, sig| {
            if sig.len() != 256 {
                return Err(WritingError::Message(
                    "Invalid chat message signature length".into(),
                ));
            }
            w.write_slice(sig)
        })?;
        write.write_string_bounded(&self.message, 256)?;
        write.write_i64_be(self.timestamp)?;
        write.write_i64_be(self.salt)?;
        write.write_list(&self.previous_messages, |w, prev| prev.write(w))?;
        write.write_option(&self.unsigned_content, |w, text| {
            w.write_slice(&text.encode())
        })?;
        match &self.filter_type {
            FilterType::PassThrough => write.write_var_int(&VarInt(0))?,
            FilterType::FullyFiltered => write.write_var_int(&VarInt(1))?,
            FilterType::PartiallyFiltered(bits) => {
                write.write_var_int(&VarInt(2))?;
                write.write_var_int(&bits.0.len().into())?;
                for word in bits.0.iter() {
                    write.write_i64_be(*word)?;
                }
            }
        }
        write.write_var_int(&self.chat_type)?;
        write.write_slice(&self.sender_name.encode())?;
        write.write_option(&self.target_name, |w, text| w.write_slice(&text.encode()))
    }
}

#[derive(Clone)]
pub enum PreviousMessage {
    /// Cached signature reference (`cache_id + 1`).
    Indexed(VarInt),
    /// Full inline 256-byte signature (`id = 0` on the wire).
    Full([u8; 256]),
}

impl PreviousMessage {
    pub fn write(&self, write: &mut impl Write) -> Result<(), WritingError> {
        match self {
            Self::Indexed(id) => write.write_var_int(id),
            Self::Full(sig) => {
                write.write_var_int(&VarInt(0))?;
                write.write_slice(sig)
            }
        }
    }
}

pub enum FilterType {
    /// Message is not filtered at all
    PassThrough,
    /// Message is fully filtered
    FullyFiltered,
    /// Only some characters in the message are filtered
    PartiallyFiltered(BitSet),
}
