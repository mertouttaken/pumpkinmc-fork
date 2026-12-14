use pumpkin_data::packet::clientbound::CONFIG_DISCONNECT;
use pumpkin_macros::packet;
use pumpkin_util::text::TextComponent;

#[derive(serde::Serialize)]
#[packet(CONFIG_DISCONNECT)]
pub struct CConfigDisconnect<'a> {
    pub reason: &'a TextComponent,
}

impl<'a> CConfigDisconnect<'a> {
    pub fn new(reason: &'a TextComponent) -> Self {
        Self { reason }
    }
}
