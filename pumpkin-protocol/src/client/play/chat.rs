use std::io::Write;

use pumpkin_data::packet::clientbound::{
    PLAY_CUSTOM_CHAT_COMPLETIONS, PLAY_DELETE_CHAT, PLAY_SET_PLAYER_TEAM, PLAY_TAB_LIST,
};
use pumpkin_macros::packet;
use pumpkin_util::text::TextComponent;

use crate::{
    ClientPacket, VarInt,
    ser::{NetworkWriteExt, WritingError},
};

#[derive(Clone, Copy)]
pub enum ChatCompletionAction {
    Add = 0,
    Remove = 1,
    Set = 2,
}

#[packet(PLAY_CUSTOM_CHAT_COMPLETIONS)]
pub struct CCustomChatCompletions<'a> {
    pub action: ChatCompletionAction,
    pub entries: &'a [String],
}

impl ClientPacket for CCustomChatCompletions<'_> {
    fn write_packet_data(&self, mut write: impl Write) -> Result<(), WritingError> {
        write.write_var_int(&VarInt(self.action as i32))?;
        write.write_list(self.entries, |w, entry| w.write_string(entry))
    }
}

#[derive(Clone)]
pub enum PackedSignature {
    /// Cached signature reference (`cache_id + 1`).
    Indexed(VarInt),
    /// Full inline 256-byte signature (`id = 0` on the wire).
    Full([u8; 256]),
}

#[packet(PLAY_DELETE_CHAT)]
pub struct CDeleteChat {
    pub signature: PackedSignature,
}

impl ClientPacket for CDeleteChat {
    fn write_packet_data(&self, mut write: impl Write) -> Result<(), WritingError> {
        match &self.signature {
            PackedSignature::Indexed(id) => write.write_var_int(id),
            PackedSignature::Full(sig) => {
                write.write_var_int(&VarInt(0))?;
                write.write_slice(sig)
            }
        }
    }
}

#[packet(PLAY_TAB_LIST)]
pub struct CTabList<'a> {
    pub header: &'a TextComponent,
    pub footer: &'a TextComponent,
}

impl ClientPacket for CTabList<'_> {
    fn write_packet_data(&self, mut write: impl Write) -> Result<(), WritingError> {
        write.write_slice(&self.header.encode())?;
        write.write_slice(&self.footer.encode())
    }
}

#[derive(Clone)]
pub struct TeamInfo {
    pub display_name: TextComponent,
    pub friendly_flags: u8,
    pub name_tag_visibility: String,
    pub collision_rule: String,
    pub color: VarInt,
    pub prefix: TextComponent,
    pub suffix: TextComponent,
}

impl TeamInfo {
    fn write(&self, write: &mut impl Write) -> Result<(), WritingError> {
        write.write_slice(&self.display_name.encode())?;
        write.write_u8_be(self.friendly_flags)?;
        write.write_string(&self.name_tag_visibility)?;
        write.write_string(&self.collision_rule)?;
        write.write_var_int(&self.color)?;
        write.write_slice(&self.prefix.encode())?;
        write.write_slice(&self.suffix.encode())
    }
}

pub enum TeamMethod<'a> {
    Create {
        info: &'a TeamInfo,
        entities: &'a [String],
    },
    Remove,
    Update(&'a TeamInfo),
    AddEntities(&'a [String]),
    RemoveEntities(&'a [String]),
}

#[packet(PLAY_SET_PLAYER_TEAM)]
pub struct CSetPlayerTeam<'a> {
    pub name: &'a str,
    pub method: TeamMethod<'a>,
}

impl ClientPacket for CSetPlayerTeam<'_> {
    fn write_packet_data(&self, mut write: impl Write) -> Result<(), WritingError> {
        write.write_string(self.name)?;
        match &self.method {
            TeamMethod::Create { info, entities } => {
                write.write_u8_be(0)?;
                info.write(&mut write)?;
                write.write_list(entities, |w, e| w.write_string(e))
            }
            TeamMethod::Remove => write.write_u8_be(1),
            TeamMethod::Update(info) => {
                write.write_u8_be(2)?;
                info.write(&mut write)
            }
            TeamMethod::AddEntities(entities) => {
                write.write_u8_be(3)?;
                write.write_list(entities, |w, e| w.write_string(e))
            }
            TeamMethod::RemoveEntities(entities) => {
                write.write_u8_be(4)?;
                write.write_list(entities, |w, e| w.write_string(e))
            }
        }
    }
}
