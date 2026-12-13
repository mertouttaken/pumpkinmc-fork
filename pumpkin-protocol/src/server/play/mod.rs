mod chat_command;
mod chat_message;
mod chunk_batch;
mod click_container;
mod client_command;
mod client_information;
mod client_tick_end;
mod close_container;
mod command_suggestion;
mod confirm_teleport;
mod cookie_response;
mod interact;
mod keep_alive;
mod pick_item;
mod ping_request;
mod player_abilities;
mod player_action;
mod player_command;
mod player_ground;
mod player_input;
mod player_loaded;
mod player_position;
mod player_position_rotation;
mod player_rotation;
mod set_creative_slot;
mod set_held_item;
mod swing_arm;
mod update_sign;
mod use_item;
mod use_item_on;

pub use chat_command::*;
pub use chat_message::*;
pub use chunk_batch::*;
pub use click_container::*;
pub use client_command::*;
pub use client_information::*;
pub use client_tick_end::*;
pub use close_container::*;
pub use command_suggestion::*;
pub use confirm_teleport::*;
pub use cookie_response::*;
pub use interact::*;
pub use keep_alive::*;
pub use pick_item::*;
pub use ping_request::*;
pub use player_abilities::*;
pub use player_action::*;
pub use player_command::*;
pub use player_ground::*;
pub use player_input::*;
pub use player_loaded::*;
pub use player_position::*;
pub use player_position_rotation::*;
pub use player_rotation::*;
pub use set_creative_slot::*;
pub use set_held_item::*;
pub use swing_arm::*;
pub use update_sign::*;
pub use use_item::*;
pub use use_item_on::*;

use pumpkin_data::packet::serverbound::PLAY_CONTAINER_BUTTON_CLICK;
#[derive(serde::Deserialize)]
#[pumpkin_macros::packet(PLAY_CONTAINER_BUTTON_CLICK)]
pub struct SMenuButton {
    pub window: crate::VarInt,
    pub button: crate::VarInt,
}

use pumpkin_data::packet::serverbound::PLAY_MOVE_VEHICLE;
#[derive(serde::Deserialize)]
#[pumpkin_macros::packet(PLAY_MOVE_VEHICLE)]
pub struct SVehicleMove {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub ground: bool,
}

/// Protocol 769 packs onGround in bit 0 and horizontal collision in bit 1.

#[derive(serde::Deserialize, serde::Serialize, Clone, Copy)]
#[serde(transparent)]
pub struct MovementFlags(pub u8);
impl MovementFlags {
    pub fn grounded(self) -> bool {
        self.0 & 1 != 0
    }
    pub fn horizontal_collision(self) -> bool {
        self.0 & 2 != 0
    }
}
#[cfg(test)]
mod movement_tests {
    use super::SSetPlayerGround;
    use crate::ServerPacket;

    #[test]
    fn horizontal_collision_is_independent_of_ground_contact() {
        for (flags, expected) in [(0_u8, false), (1, true), (2, false), (3, true)] {
            let packet = SSetPlayerGround::read(&[flags][..]).unwrap();
            assert_eq!(packet.flags.grounded(), expected);
            assert_eq!(packet.flags.horizontal_collision(), flags & 2 != 0);
        }
    }
}
