use std::sync::Arc;

use crate::{
    command::{dispatcher::CommandDispatcher, tree::NodeType},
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

struct SignedCommandEnvelope {
    command: String,
    timestamp: i64,
    salt: i64,
    signatures: Vec<(String, [u8; 256])>,
    offset: i32,
    acknowledged: [u8; 3],
}

fn read_signed_command(mut input: &[u8]) -> Result<SignedCommandEnvelope, ReadingError> {
    let command = command_text(&mut input, 256)?;
    let timestamp = input.get_i64_be()?;
    let salt = input.get_i64_be()?;
    let count = input.get_var_int()?.0;
    if !(0..=8).contains(&count) {
        return Err(invalid());
    }
    let mut signatures = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let name = command_text(&mut input, 16)?;
        let raw = input.read_boxed_slice(256)?;
        let sig: [u8; 256] = raw.as_ref().try_into().map_err(|_| invalid())?;
        signatures.push((name, sig));
    }
    let offset = input.get_var_int()?.0;
    if offset < 0 || input.len() != 3 || input[2] & 0xf0 != 0 {
        return Err(invalid());
    }
    let acknowledged = [input[0], input[1], input[2]];
    Ok(SignedCommandEnvelope {
        command,
        timestamp,
        salt,
        signatures,
        offset,
        acknowledged,
    })
}

/// Resolves the raw signed argument substring for `arg_name` from a command line
/// using the registered command tree structure.
fn extract_signed_argument<'a>(
    dispatcher: &CommandDispatcher,
    command: &'a str,
    arg_name: &str,
) -> Option<&'a str> {
    let trimmed = command.strip_prefix('/').unwrap_or(command);
    let first_space = trimmed.find(' ')?;
    let label = &trimmed[..first_space];
    let tree = dispatcher.get_tree(label).ok()?;
    let rest = trimmed[first_space..].trim_start_matches(' ');
    walk_command_arg(&tree.nodes, &tree.children, rest, arg_name)
}

fn walk_command_arg<'a>(
    nodes: &[crate::command::tree::Node],
    children: &[usize],
    remaining: &'a str,
    target_name: &str,
) -> Option<&'a str> {
    if remaining.is_empty() {
        return None;
    }
    let (token, after) = match remaining.find(' ') {
        Some(idx) => (&remaining[..idx], remaining[idx..].trim_start_matches(' ')),
        None => (remaining, ""),
    };
    for &idx in children {
        let node = &nodes[idx];
        match &node.node_type {
            NodeType::Literal { string, .. } => {
                if *string == token
                    && let Some(found) = walk_command_arg(nodes, &node.children, after, target_name)
                {
                    return Some(found);
                }
            }
            NodeType::Argument { name, .. } => {
                if *name == target_name {
                    return Some(remaining);
                }
                if let Some(found) = walk_command_arg(nodes, &node.children, after, target_name) {
                    return Some(found);
                }
            }
            NodeType::Require { .. } => {
                if let Some(found) = walk_command_arg(nodes, &node.children, remaining, target_name)
                {
                    return Some(found);
                }
            }
            NodeType::ExecuteLeaf { .. } => {}
        }
    }
    None
}

impl Player {
    pub(crate) async fn handle_signed_command(
        self: &Arc<Self>,
        server: &Arc<Server>,
        payload: &[u8],
    ) -> Result<(), Box<dyn PumpkinError>> {
        let envelope = read_signed_command(payload)?;
        let last_seen = {
            let mut state = self.chat.lock().await;
            match state
                .validator
                .apply_update(envelope.offset, &envelope.acknowledged)
            {
                Ok(seen) => seen,
                Err(_) => {
                    drop(state);
                    self.kick(TextComponent::translate(
                        "multiplayer.disconnect.chat_validation_failed",
                        [],
                    ))
                    .await;
                    return Ok(());
                }
            }
        };

        if !envelope.signatures.is_empty() {
            let dispatcher = server.command_dispatcher.read().await;
            let mut resolved = Vec::with_capacity(envelope.signatures.len());
            for (name, sig) in &envelope.signatures {
                let Some(value) = extract_signed_argument(&dispatcher, &envelope.command, name)
                else {
                    self.send_system_message(&TextComponent::text(
                        "Could not verify signed command argument.",
                    ))
                    .await;
                    return Ok(());
                };
                resolved.push((value.to_string(), *sig));
            }
            drop(dispatcher);

            let verified = {
                let mut state = self.chat.lock().await;
                if let Some(mut candidate) = state.session.clone() {
                    let all_ok = resolved.iter().all(|(value, sig)| {
                        candidate
                            .verify_and_advance(
                                self.gameprofile.id,
                                envelope.timestamp,
                                envelope.salt,
                                value,
                                &last_seen,
                                sig,
                            )
                            .is_some()
                    });
                    if all_ok {
                        state.session = Some(candidate);
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            };
            if !verified {
                self.send_system_message(&TextComponent::text(
                    "Signed command signature verification failed.",
                ))
                .await;
                return Ok(());
            }
        }

        let event = emit(PlayerCommandPreprocessEvent {
            player: self.clone(),
            command: envelope.command,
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
    use super::read_signed_command;

    #[test]
    fn command_requires_complete_envelope_and_bounds() {
        let mut packet = vec![1, b'x'];
        packet.extend([0; 16]);
        packet.extend([0; 5]);
        let env = read_signed_command(&packet).unwrap();
        assert_eq!(env.command, "x");
        assert!(env.signatures.is_empty());
        for end in 0..packet.len() {
            assert!(read_signed_command(&packet[..end]).is_err());
        }
        packet[18] = 1;
        packet.splice(19..19, [1, b'a'].into_iter().chain([0; 256]));
        let signed = read_signed_command(&packet).unwrap();
        assert_eq!(signed.signatures.len(), 1);
        assert_eq!(signed.signatures[0].0, "a");
        packet.push(0);
        assert!(read_signed_command(&packet).is_err());
    }
}
