use std::sync::Arc;

use crate::{
    entity::player::Player,
    error::PumpkinError,
    net::workstations,
    plugin::{emit, gameplay::PlayerCommandPreprocessEvent},
    server::Server,
};
use pumpkin_protocol::{
    ser::{NetworkReadExt, ReadingError},
    server::play::SChatCommand,
};
use pumpkin_util::text::TextComponent;
use pumpkin_world::item::ItemStack;

fn invalid() -> ReadingError {
    ReadingError::Message("Invalid play packet fields".into())
}

fn command_text(input: &mut &[u8], max: usize) -> Result<String, ReadingError> {
    let value = input.get_string_bounded(3 * max)?;
    if value.encode_utf16().count() > max
        || value
            .chars()
            .any(|c| c < ' ' || c == '\u{7f}' || c == '\u{a7}')
    {
        return Err(invalid());
    }
    Ok(value)
}

// A client without a chat session can also send this envelope with zero signatures.
// Never downgrade signed arguments to a plain command without verifying their chain.
fn read_command(mut input: &[u8]) -> Result<Option<String>, ReadingError> {
    let command = command_text(&mut input, 256)?;
    let _timestamp = input.get_i64_be()?;
    let _salt = input.get_i64_be()?;
    let count = input.get_var_int()?.0;
    if !(0..=8).contains(&count) {
        return Err(invalid());
    }
    for _ in 0..count {
        let _name = command_text(&mut input, 16)?;
        let _signature = input.read_boxed_slice(256)?;
    }
    let offset = input.get_var_int()?.0;
    if offset < 0 || input.len() != 3 || input[2] & 0xf0 != 0 {
        return Err(invalid());
    }
    Ok((count == 0).then_some(command))
}

impl Player {
    pub(crate) async fn handle_signed_command(
        self: &Arc<Self>,
        server: &Arc<Server>,
        payload: &[u8],
    ) -> Result<(), Box<dyn PumpkinError>> {
        let Some(command) = read_command(payload)? else {
            self.send_system_message(&TextComponent::text(
                "This server cannot verify signed command arguments.",
            ))
            .await;
            return Ok(());
        };
        let event = emit(PlayerCommandPreprocessEvent {
            player: self.clone(),
            command,
            cancelled: false,
        })
        .await;
        if !event.cancelled {
            self.handle_chat_command(
                server,
                &SChatCommand {
                    command: event.command,
                },
            )
            .await;
        }
        Ok(())
    }

    pub(crate) async fn handle_bundle_selection(
        &self,
        mut payload: &[u8],
    ) -> Result<(), Box<dyn PumpkinError>> {
        let slot = payload.get_var_int()?.0;
        let index = payload.get_var_int()?.0;
        if !payload.is_empty()
            || !(0..=i16::MAX as i32).contains(&slot)
            || !(-1..64).contains(&index)
        {
            return Err(invalid().into());
        }
        // Selection is transient. Recheck the live menu under its click lock before extraction.
        *self
            .bundle_selection
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = usize::try_from(index)
            .ok()
            .map(|i| (self.open_container.load(), slot as usize, i));
        Ok(())
    }

    pub(crate) fn bundle_click(
        &self,
        slot: usize,
        cursor: &mut Option<ItemStack>,
        target: &mut Option<ItemStack>,
    ) -> bool {
        let selected = self
            .bundle_selection
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some((window, selected_slot, index)) = selected
            && window == self.open_container.load()
            && selected_slot == slot
            && cursor.is_none()
            && let Some(bag) = target.as_mut()
            && bag.item.registry_key.ends_with("bundle")
            && let Some(mut items) = workstations::unpack(bag, 40, 64)
            && index < items.len()
            && items.iter().all(Option::is_some)
        {
            *cursor = items.remove(index);
            workstations::pack(bag, 40, &items);
            return true;
        }
        workstations::bundle(cursor, target)
    }
}

#[cfg(test)]
mod tests {
    use super::read_command;

    #[test]
    fn command_requires_complete_envelope_and_no_unverified_signatures() {
        let mut packet = vec![1, b'x'];
        packet.extend([0; 16]);
        packet.extend([0; 5]);
        assert_eq!(read_command(&packet).unwrap().as_deref(), Some("x"));
        for end in 0..packet.len() {
            assert!(read_command(&packet[..end]).is_err());
        }
        packet[18] = 1;
        packet.splice(19..19, [1, b'a'].into_iter().chain([0; 256]));
        assert!(read_command(&packet).unwrap().is_none());
        packet.push(0);
        assert!(read_command(&packet).is_err());
    }
}
