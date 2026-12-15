use pumpkin_util::text::TextComponent;
use uuid::Uuid;

use crate::{Property, VarInt};

#[derive(Clone, Copy)]
pub struct ChatSessionData<'a> {
    pub session_id: Uuid,
    pub expires_at: i64,
    pub public_key: &'a [u8],
    pub key_signature: &'a [u8],
}

pub enum PlayerAction<'a> {
    AddPlayer {
        name: &'a str,
        properties: &'a [Property],
    },
    InitializeChat(Option<ChatSessionData<'a>>),
    UpdateGameMode(VarInt),
    UpdateListed(bool),
    UpdateLatency(VarInt),
    UpdateDisplayName(Option<&'a TextComponent>),
    UpdateListOrder(VarInt),
    UpdateHat(bool),
}

impl PlayerAction<'_> {
    pub const ADD_PLAYER: i8 = 0x01;
    pub const INITIALIZE_CHAT: i8 = 0x02;
    pub const UPDATE_GAME_MODE: i8 = 0x04;
    pub const UPDATE_LISTED: i8 = 0x08;
    pub const UPDATE_LATENCY: i8 = 0x10;
    pub const UPDATE_DISPLAY_NAME: i8 = 0x20;
    pub const UPDATE_LIST_ORDER: i8 = 0x40;
    pub const UPDATE_HAT: i8 = -128; // 0x80
}
