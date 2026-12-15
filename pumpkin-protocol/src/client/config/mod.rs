mod add_resource_pack;
mod config_disconnect;
mod cookie_request;
mod finish_config;
mod known_packs;
mod plugin_message;
mod registry_data;
mod server_links;
mod store_cookie;
mod transfer;
mod update_tags;

pub use add_resource_pack::*;
pub use config_disconnect::*;
pub use cookie_request::*;
pub use finish_config::*;
pub use known_packs::*;
pub use plugin_message::*;
pub use registry_data::*;
pub use server_links::*;
pub use store_cookie::*;
pub use transfer::*;
pub use update_tags::*;

use pumpkin_data::packet::clientbound::{
    CONFIG_KEEP_ALIVE, CONFIG_PING, CONFIG_RESET_CHAT, CONFIG_UPDATE_ENABLED_FEATURES,
};
#[pumpkin_macros::packet(CONFIG_RESET_CHAT)]
pub struct CResetChat;
impl crate::ClientPacket for CResetChat {
    fn write_packet_data(&self, _: impl std::io::Write) -> Result<(), crate::ser::WritingError> {
        Ok(())
    }
}
#[derive(serde::Serialize)]
#[pumpkin_macros::packet(CONFIG_KEEP_ALIVE)]
pub struct CConfigKeepAlive {
    pub id: i64,
}
#[derive(serde::Serialize)]
#[pumpkin_macros::packet(CONFIG_PING)]
pub struct CConfigPing {
    pub id: i32,
}
#[pumpkin_macros::packet(CONFIG_UPDATE_ENABLED_FEATURES)]
pub struct CEnabledFeatures {
    pub minecart_improvements: bool,
}
impl crate::ClientPacket for CEnabledFeatures {
    fn write_packet_data(
        &self,
        mut w: impl std::io::Write,
    ) -> Result<(), crate::ser::WritingError> {
        use crate::ser::NetworkWriteExt;
        w.write_var_int(&crate::VarInt(if self.minecart_improvements {
            2
        } else {
            1
        }))?;
        w.write_string("minecraft:vanilla")?;
        if self.minecart_improvements {
            w.write_string("minecraft:minecart_improvements")?;
        }
        Ok(())
    }
}

mod session;
pub use session::*;
