use std::io::Write;

use pumpkin_data::{
    fluid::Fluid,
    packet::clientbound::CONFIG_UPDATE_TAGS,
    tag::{RegistryKey, get_registry_key_tags},
};
use pumpkin_macros::packet;
use pumpkin_world::block::registry;

use crate::{
    ClientPacket,
    codec::{identifier::Identifier, var_int::VarInt},
    ser::{NetworkWriteExt, WritingError},
};

#[packet(CONFIG_UPDATE_TAGS)]
pub struct CUpdateTags<'a> {
    tags: &'a [RegistryKey],
    registry_id: fn(&RegistryKey, &str) -> Option<usize>,
}

impl<'a> CUpdateTags<'a> {
    pub fn new(
        tags: &'a [RegistryKey],
        registry_id: fn(&RegistryKey, &str) -> Option<usize>,
    ) -> Self {
        Self { tags, registry_id }
    }
}

pub fn write_tags_payload(
    tags: &[RegistryKey],
    registry_id: fn(&RegistryKey, &str) -> Option<usize>,
    mut write: impl Write,
) -> Result<(), WritingError> {
    write.write_list(tags, |p, registry_key| {
        p.write_identifier(&Identifier::vanilla(registry_key.identifier_string()))?;

        let values = get_registry_key_tags(registry_key);
        p.write_var_int(&VarInt::from(values.len()))?;
        for (key, values) in values.iter() {
            // This is technically an `Identifier` but same thing
            p.write_string_bounded(key, u16::MAX as usize)?;
            p.write_list(values, |p, string_id| {
                let id = match registry_key {
                    RegistryKey::Block => registry::get_block(string_id).map(|b| b.id as i32),
                    RegistryKey::Fluid => Fluid::ident_to_fluid_id(string_id).map(|id| id as i32),
                    RegistryKey::Item => {
                        pumpkin_data::item::Item::from_registry_key(string_id).map(|i| i.id as i32)
                    }
                    RegistryKey::EntityType => {
                        pumpkin_data::entity::EntityType::from_name(string_id).map(|e| e.id as i32)
                    }
                    RegistryKey::Enchantment | RegistryKey::BannerPattern => {
                        (registry_id)(registry_key, string_id).map(|id| id as i32)
                    }
                    _ => None,
                }
                .ok_or_else(|| {
                    WritingError::Message(format!(
                        "Unknown {} tag entry {string_id} in {key}",
                        registry_key.identifier_string()
                    ))
                })?;

                p.write_var_int(&VarInt::from(id))
            })?;
        }

        Ok(())
    })
}

impl ClientPacket for CUpdateTags<'_> {
    fn write_packet_data(&self, write: impl Write) -> Result<(), WritingError> {
        write_tags_payload(self.tags, self.registry_id, write)
    }
}
