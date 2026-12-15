use std::io::Write;

use pumpkin_data::packet::clientbound::{
    PLAY_AWARD_STATS, PLAY_SELECT_ADVANCEMENTS_TAB, PLAY_SERVER_DATA, PLAY_SET_TITLES_ANIMATION,
    PLAY_UPDATE_ADVANCEMENTS,
};
use pumpkin_macros::packet;
use pumpkin_util::text::TextComponent;
use serde::Serialize;

use crate::{
    ClientPacket, VarInt,
    ser::{NetworkWriteExt, WritingError},
};

#[derive(Clone, Copy)]
pub struct StatEntry {
    pub category_id: VarInt,
    pub stat_id: VarInt,
    pub value: VarInt,
}

#[packet(PLAY_AWARD_STATS)]
pub struct CAwardStats<'a> {
    pub stats: &'a [StatEntry],
}

impl ClientPacket for CAwardStats<'_> {
    fn write_packet_data(&self, mut write: impl Write) -> Result<(), WritingError> {
        write.write_list(self.stats, |w, entry| {
            w.write_var_int(&entry.category_id)?;
            w.write_var_int(&entry.stat_id)?;
            w.write_var_int(&entry.value)
        })
    }
}

#[packet(PLAY_SELECT_ADVANCEMENTS_TAB)]
pub struct CSelectAdvancementsTab<'a> {
    pub tab_id: Option<&'a str>,
}

impl ClientPacket for CSelectAdvancementsTab<'_> {
    fn write_packet_data(&self, mut write: impl Write) -> Result<(), WritingError> {
        write.write_option(&self.tab_id, |w, id| w.write_string(id))
    }
}

#[packet(PLAY_SERVER_DATA)]
pub struct CServerData<'a> {
    pub motd: &'a TextComponent,
    pub icon: Option<&'a [u8]>,
}

impl ClientPacket for CServerData<'_> {
    fn write_packet_data(&self, mut write: impl Write) -> Result<(), WritingError> {
        write.write_slice(&self.motd.encode())?;
        write.write_option(&self.icon, |w, png| {
            w.write_var_int(&png.len().into())?;
            w.write_slice(png)
        })
    }
}

#[derive(Serialize)]
#[packet(PLAY_SET_TITLES_ANIMATION)]
pub struct CSetTitleAnimation {
    pub fade_in: i32,
    pub stay: i32,
    pub fade_out: i32,
}

#[derive(Clone)]
pub struct AdvancementDisplay {
    pub title: TextComponent,
    pub description: TextComponent,
    pub icon_item_id: i32,
    pub frame_type: VarInt,
    pub background_texture: Option<String>,
    pub show_toast: bool,
    pub hidden: bool,
    pub x: f32,
    pub y: f32,
}

impl AdvancementDisplay {
    fn write(&self, write: &mut impl Write) -> Result<(), WritingError> {
        write.write_slice(&self.title.encode())?;
        write.write_slice(&self.description.encode())?;
        // Protocol 769 ItemStack: count = 1, item_id, 0 added components, 0 removed components.
        write.write_var_int(&VarInt(1))?;
        write.write_var_int(&VarInt(self.icon_item_id))?;
        write.write_var_int(&VarInt(0))?;
        write.write_var_int(&VarInt(0))?;
        write.write_var_int(&self.frame_type)?;
        let mut flags: i32 = 0;
        if self.background_texture.is_some() {
            flags |= 0x01;
        }
        if self.show_toast {
            flags |= 0x02;
        }
        if self.hidden {
            flags |= 0x04;
        }
        write.write_i32_be(flags)?;
        if let Some(bg) = &self.background_texture {
            write.write_string(bg)?;
        }
        write.write_f32_be(self.x)?;
        write.write_f32_be(self.y)
    }
}

#[derive(Clone)]
pub struct AdvancementHolder {
    pub id: String,
    pub parent_id: Option<String>,
    pub display: Option<AdvancementDisplay>,
    pub requirements: Vec<Vec<String>>,
    pub sends_telemetry_event: bool,
}

#[packet(PLAY_UPDATE_ADVANCEMENTS)]
pub struct CUpdateAdvancements<'a> {
    pub reset: bool,
    pub added: &'a [AdvancementHolder],
    pub removed: &'a [String],
    pub progress: &'a [(String, Vec<(String, Option<i64>)>)],
}

impl ClientPacket for CUpdateAdvancements<'_> {
    fn write_packet_data(&self, mut write: impl Write) -> Result<(), WritingError> {
        write.write_bool(self.reset)?;
        write.write_list(self.added, |w, adv| {
            w.write_string(&adv.id)?;
            w.write_option(&adv.parent_id, |w, parent| w.write_string(parent))?;
            w.write_option(&adv.display, |w, display| display.write(w))?;
            w.write_list(&adv.requirements, |w, group| {
                w.write_list(group, |w, req| w.write_string(req))
            })?;
            w.write_bool(adv.sends_telemetry_event)
        })?;
        write.write_list(self.removed, |w, id| w.write_string(id))?;
        write.write_list(self.progress, |w, (adv_id, criteria)| {
            w.write_string(adv_id)?;
            w.write_list(criteria, |w, (crit_id, achieved)| {
                w.write_string(crit_id)?;
                w.write_option(achieved, |w, millis| w.write_i64_be(*millis))
            })
        })
    }
}
