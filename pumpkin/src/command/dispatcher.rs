use pumpkin_protocol::client::play::CommandSuggestion;
use pumpkin_util::permission::PermissionLvl;
use pumpkin_util::text::TextComponent;

use super::args::ConsumedArgs;

use crate::command::CommandSender;
use crate::command::dispatcher::CommandError::{
    GeneralCommandIssue, InvalidConsumption, InvalidRequirement, OtherPumpkin, PermissionDenied,
};
use crate::command::tree::{Command, CommandTree, NodeType, RawArgs};
use crate::error::PumpkinError;
use crate::server::Server;
use pumpkin_util::text::color::{Color, NamedColor};
use std::collections::{HashMap, HashSet};

#[derive(Debug)]
pub enum CommandError {
    /// This error means that there was an error while parsing a previously consumed argument.
    /// That only happens when consumption is wrongly implemented, as it should ensure parsing may
    /// never fail.
    InvalidConsumption(Option<String>),

    /// Return this if a condition that a [`Node::Require`] should ensure is met is not met.
    InvalidRequirement,

    PermissionDenied,

    OtherPumpkin(Box<dyn PumpkinError>),

    GeneralCommandIssue(String),
}

impl CommandError {
    pub fn into_string_or_pumpkin_error(self, cmd: &str) -> Result<String, Box<dyn PumpkinError>> {
        match self {
            InvalidConsumption(s) => {
                log::error!(
                    "Error while parsing command \"{cmd}\": {s:?} was consumed, but couldn't be parsed"
                );
                Ok("Internal error (See logs for details)".into())
            }
            InvalidRequirement => {
                log::error!(
                    "Error while parsing command \"{cmd}\": a requirement that was expected was not met."
                );
                Ok("Internal error (See logs for details)".into())
            }
            PermissionDenied => {
                log::warn!("Permission denied for command \"{cmd}\"");
                Ok("I'm sorry, but you do not have permission to perform this command. Please contact the server administrator if you believe this is an error.".into())
            }
            GeneralCommandIssue(s) => Ok(s),
            OtherPumpkin(e) => Err(e),
        }
    }
}

#[derive(Default)]
pub struct CommandDispatcher {
    pub(crate) commands: HashMap<String, Command>,
    pub(crate) permissions: HashMap<String, PermissionLvl>,
    pub(crate) console_only: HashSet<String>,
}

/// Created only after all applicable command events have accepted the text.
pub(crate) struct PreparedCommand(String);

/// Stores registered [`CommandTree`]s and dispatches commands to them.
impl CommandDispatcher {
    // Network and console entry points run callbacks before taking the dispatcher lock.
    pub(crate) async fn prepare(
        sender: &CommandSender,
        command: String,
    ) -> Option<PreparedCommand> {
        use crate::plugin::{
            emit,
            gameplay::PlayerCommandPreprocessEvent,
            player::player_command_send::PlayerCommandSendEvent,
            server::server_command::{ServerCommandEvent, ServerCommandSource},
        };
        match sender {
            CommandSender::Player(player) => {
                let first = emit(PlayerCommandPreprocessEvent {
                    player: player.clone(),
                    command,
                    cancelled: false,
                })
                .await;
                if first.cancelled {
                    return None;
                }
                let event = emit(PlayerCommandSendEvent::new(player.clone(), first.command)).await;
                if event.cancelled {
                    return None;
                }
                if pumpkin_config::advanced_config().commands.log_console
                    && player
                        .world()
                        .await
                        .gamerules
                        .read()
                        .unwrap_or_else(|e| e.into_inner())
                        .log_admin_commands
                {
                    log::info!(
                        "Player ({}): executed command /{}",
                        player.gameprofile.name,
                        event.command
                    );
                }
                Some(PreparedCommand(event.command))
            }
            CommandSender::Block(..) => Some(PreparedCommand(command)),
            CommandSender::Console | CommandSender::Rcon(_) => {
                let mut event = ServerCommandEvent::new(command);
                if matches!(sender, CommandSender::Rcon(_)) {
                    event.source = ServerCommandSource::Rcon;
                }
                let event = emit(event).await;
                (!event.cancelled).then_some(PreparedCommand(event.command))
            }
        }
    }

    pub async fn handle_command<'a>(
        &'a self,
        sender: &mut CommandSender,
        server: &'a Server,
        cmd: &'a str,
    ) {
        if let Some(prepared) = Self::prepare(sender, cmd.to_owned()).await {
            self.execute_prepared(sender, server, prepared).await;
        }
    }

    pub(crate) async fn run_block(
        world: std::sync::Arc<crate::world::World>,
        pos: pumpkin_util::math::position::BlockPos,
        server: &Server,
        raw: &str,
    ) -> bool {
        let mut sender = CommandSender::Block(world.clone(), pos.to_f64().add_raw(0.5, 0.5, 0.5));
        let cmd = raw.trim().trim_start_matches('/');
        let mut commands = Vec::new();
        if let Some(rest) = cmd.strip_prefix("execute as @a run ") {
            let players = server.get_all_players().await;
            let max = world
                .gamerules
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .max_command_fork_count
                .max(0) as usize;
            if players.len() > max {
                return false;
            }
            // Keep the block's permission level and origin for every branch.
            for player in players {
                let mut words: Vec<_> = rest.split_whitespace().collect();
                if words.iter().any(|word| *word == "@s") {
                    for word in &mut words {
                        if *word == "@s" {
                            *word = &player.gameprofile.name;
                        }
                    }
                    commands.push(words.join(" "));
                } else {
                    commands.push(rest.to_owned());
                }
            }
        } else {
            commands.push(cmd.to_owned());
        }
        let mut success = false;
        for line in &commands {
            let resolved = {
                server
                    .command_dispatcher
                    .read()
                    .await
                    .resolve_tree(&sender, line)
            };
            if let Ok((tree, args)) = resolved {
                success |= Self::execute_tree(&tree, &mut sender, server, &args)
                    .await
                    .is_ok();
            }
        }
        success
    }

    pub(crate) async fn run_prepared(
        sender: &mut CommandSender,
        server: &Server,
        prepared: PreparedCommand,
    ) {
        let cmd = prepared.0.as_str();
        let resolved = {
            let dispatcher = server.command_dispatcher.read().await;
            dispatcher.resolve_tree(sender, cmd)
        };
        let result = match resolved {
            Ok((tree, raw_args)) => Self::execute_tree(&tree, sender, server, &raw_args).await,
            Err(err) => Err(err),
        };
        if let Err(e) = result {
            match e.into_string_or_pumpkin_error(cmd) {
                Ok(err) => {
                    sender
                        .send_message(
                            TextComponent::text(err)
                                .color_named(pumpkin_util::text::color::NamedColor::Red),
                        )
                        .await;
                }
                Err(pumpkin_error) => {
                    pumpkin_error.log();
                    sender.send_message(TextComponent::text("Unknown internal error occurred while running command. Please see server log").color(Color::Named(NamedColor::Red))).await;
                }
            }
        }
    }

    pub(crate) async fn execute_prepared(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        prepared: PreparedCommand,
    ) {
        let cmd = prepared.0.as_str();
        if let Err(e) = self.dispatch(sender, server, cmd).await {
            match e.into_string_or_pumpkin_error(cmd) {
                Ok(err) => {
                    sender
                        .send_message(
                            TextComponent::text(err)
                                .color_named(pumpkin_util::text::color::NamedColor::Red),
                        )
                        .await;
                }
                Err(pumpkin_error) => {
                    pumpkin_error.log();
                    sender.send_message(TextComponent::text("Unknown internal error occurred while running command. Please see server log").color(Color::Named(NamedColor::Red))).await;
                }
            }
        }
    }

    /// Resolve the tree under a short read lock so suggestion consumers can safely re-read the dispatcher.
    pub(crate) async fn suggest(
        src: &mut CommandSender,
        server: &Server,
        cmd: &str,
    ) -> Vec<CommandSuggestion> {
        let Some((tree, raw_args)) = ({
            let dispatcher = server.command_dispatcher.read().await;
            dispatcher.resolve_suggestion_tree(src, cmd)
        }) else {
            return Vec::new();
        };
        Self::suggest_with_tree(&tree, src, server, &raw_args, cmd).await
    }

    fn resolve_suggestion_tree<'a>(
        &self,
        src: &CommandSender,
        cmd: &'a str,
    ) -> Option<(CommandTree, Vec<&'a str>)> {
        let mut parts = cmd.split_whitespace();
        let key = parts.next()?;
        let raw_args: Vec<&str> = parts.rev().collect();

        if self.console_only.contains(key) && !matches!(src, CommandSender::Console) {
            return None;
        }
        let permission = self.permissions.get(key)?;
        if !src.has_permission_lvl(*permission) {
            return None;
        }
        let tree = self.get_tree(key).ok()?.clone();
        Some((tree, raw_args))
    }

    async fn suggest_with_tree(
        tree: &CommandTree,
        src: &mut CommandSender,
        server: &Server,
        raw_args: &[&str],
        cmd: &str,
    ) -> Vec<CommandSuggestion> {
        let mut suggestions = HashSet::new();

        // try paths and collect the nodes that fail
        // todo: make this more fine-grained
        for path in tree.iter_paths() {
            match Self::try_find_suggestions_on_path(
                src,
                server,
                &path,
                tree,
                &mut raw_args.to_vec(),
                cmd,
            )
            .await
            {
                Err(InvalidConsumption(s)) => {
                    log::error!(
                        "Error while parsing command \"{cmd}\": {s:?} was consumed, but couldn't be parsed"
                    );
                    return Vec::new();
                }
                Err(InvalidRequirement) => {
                    log::error!(
                        "Error while parsing command \"{cmd}\": a requirement that was expected was not met."
                    );
                    return Vec::new();
                }
                Err(PermissionDenied) => {
                    log::warn!("Permission denied for command \"{cmd}\"");
                    return Vec::new();
                }
                Err(GeneralCommandIssue(issue)) => {
                    log::error!("Error while parsing command \"{cmd}\": {issue}");
                    return Vec::new();
                }
                Err(OtherPumpkin(e)) => {
                    log::error!("Error while parsing command \"{cmd}\": {e}");
                    return Vec::new();
                }
                Ok(Some(new_suggestions)) => {
                    suggestions.extend(new_suggestions);
                }
                Ok(None) => {}
            }
        }

        let mut suggestions = Vec::from_iter(suggestions);
        suggestions.sort_by(|a, b| a.suggestion.cmp(&b.suggestion));
        suggestions
    }

    fn resolve_tree<'a>(
        &self,
        src: &CommandSender,
        cmd: &'a str,
    ) -> Result<(CommandTree, Vec<&'a str>), CommandError> {
        // Other languages dont use the ascii whitespace
        let mut parts = cmd.split_whitespace();
        let key = parts
            .next()
            .ok_or(GeneralCommandIssue("Empty Command".to_string()))?;
        let raw_args: Vec<&str> = parts.rev().collect();

        if !self.commands.contains_key(key) {
            return Err(GeneralCommandIssue(
                pumpkin_config::advanced_config()
                    .messages
                    .unknown_command
                    .replace("{command}", key.as_ref()),
            ));
        }

        let Some(permission) = self.permissions.get(key) else {
            return Err(GeneralCommandIssue(
                "Permission for Command not found".to_string(),
            ));
        };

        if self.console_only.contains(key) && !matches!(src, CommandSender::Console) {
            return Err(PermissionDenied);
        }

        if !src.has_permission_lvl(*permission) {
            return Err(PermissionDenied);
        }

        Ok((self.get_tree(key)?.clone(), raw_args))
    }

    async fn execute_tree(
        tree: &CommandTree,
        src: &mut CommandSender,
        server: &Server,
        raw_args: &[&str],
    ) -> Result<(), CommandError> {
        // try paths until fitting path is found
        for path in tree.iter_paths() {
            if Self::try_is_fitting_path(src, server, &path, tree, &mut raw_args.to_vec()).await? {
                return Ok(());
            }
        }
        Err(GeneralCommandIssue(format!(
            "Invalid Syntax. Usage: {tree}"
        )))
    }

    /// Execute a command using its corresponding [`CommandTree`].
    async fn dispatch<'a>(
        &'a self,
        src: &mut CommandSender,
        server: &'a Server,
        cmd: &'a str,
    ) -> Result<(), CommandError> {
        let (tree, raw_args) = self.resolve_tree(src, cmd)?;
        Self::execute_tree(&tree, src, server, &raw_args).await
    }

    pub(crate) fn get_tree<'a>(&'a self, key: &str) -> Result<&'a CommandTree, CommandError> {
        let command = self
            .commands
            .get(key)
            .ok_or(GeneralCommandIssue("Command not found".to_string()))?;

        match command {
            Command::Tree(tree) => Ok(tree),
            Command::Alias(target) => {
                let Some(Command::Tree(tree)) = self.commands.get(target) else {
                    log::error!(
                        "Error while parsing command alias \"{key}\": pointing to \"{target}\" which is not a valid tree"
                    );
                    return Err(GeneralCommandIssue(
                        "Internal Error (See logs for details)".into(),
                    ));
                };
                Ok(tree)
            }
        }
    }

    pub(crate) fn get_permission_lvl(&self, key: &str) -> Option<PermissionLvl> {
        self.permissions.get(key).copied()
    }

    async fn try_is_fitting_path<'a>(
        src: &mut CommandSender,
        server: &'a Server,
        path: &[usize],
        tree: &'a CommandTree,
        raw_args: &mut RawArgs<'a>,
    ) -> Result<bool, CommandError> {
        let mut parsed_args: ConsumedArgs = HashMap::new();

        for node in path.iter().map(|&i| &tree.nodes[i]) {
            match &node.node_type {
                NodeType::ExecuteLeaf { executor } => {
                    return if raw_args.is_empty() {
                        executor.execute(src, server, &parsed_args).await?;
                        Ok(true)
                    } else {
                        Ok(false)
                    };
                }
                NodeType::Literal { string, .. } => {
                    if raw_args.pop() != Some(string) {
                        return Ok(false);
                    }
                }
                NodeType::Argument { consumer, name, .. } => {
                    match consumer.consume(src, server, raw_args).await {
                        Some(consumed) => {
                            parsed_args.insert(name, consumed);
                        }
                        None => return Ok(false),
                    }
                }
                NodeType::Require { predicate, .. } => {
                    if !predicate(src) {
                        return Ok(false);
                    }
                }
            }
        }

        Ok(false)
    }

    async fn try_find_suggestions_on_path<'a>(
        src: &mut CommandSender,
        server: &'a Server,
        path: &[usize],
        tree: &'a CommandTree,
        raw_args: &mut RawArgs<'a>,
        input: &'a str,
    ) -> Result<Option<Vec<CommandSuggestion>>, CommandError> {
        let mut parsed_args: ConsumedArgs = HashMap::new();

        for node in path.iter().map(|&i| &tree.nodes[i]) {
            match &node.node_type {
                NodeType::ExecuteLeaf { .. } => {
                    return Ok(None);
                }
                NodeType::Literal { string, .. } => {
                    if raw_args.pop() != Some(string) {
                        return Ok(None);
                    }
                }
                NodeType::Argument { consumer, name } => {
                    match consumer.consume(src, server, raw_args).await {
                        Some(consumed) => {
                            parsed_args.insert(name, consumed);
                        }
                        None => {
                            return if raw_args.is_empty() {
                                let suggestions = consumer.suggest(src, server, input).await?;
                                Ok(suggestions)
                            } else {
                                Ok(None)
                            };
                        }
                    }
                }
                NodeType::Require { predicate, .. } => {
                    if !predicate(src) {
                        return Ok(None);
                    }
                }
            }
        }

        Ok(None)
    }

    /// Register a command with the dispatcher.
    pub(crate) fn register(&mut self, tree: CommandTree, permission: PermissionLvl) {
        let mut names = tree.names.iter();

        let primary_name = names.next().expect("at least one name must be provided");

        for name in names {
            self.commands
                .insert(name.to_string(), Command::Alias(primary_name.to_string()));
            self.permissions.insert(name.to_string(), permission);
        }

        self.permissions
            .insert(primary_name.to_string(), permission);
        self.commands
            .insert(primary_name.to_string(), Command::Tree(tree));
    }

    /// Register a command that can only be executed from the server console.
    pub(crate) fn register_console_only(&mut self, tree: CommandTree, permission: PermissionLvl) {
        for name in &tree.names {
            self.console_only.insert(name.clone());
        }
        self.register(tree, permission);
    }

    /// Remove a command from the dispatcher by its primary name.
    pub(crate) fn unregister(&mut self, name: &str) {
        let mut to_remove = Vec::new();
        for (key, value) in &self.commands {
            if key == name {
                to_remove.push(key.clone());
            } else if let Command::Alias(target) = value {
                if target == name {
                    to_remove.push(key.clone());
                }
            }
        }

        for key in to_remove {
            self.commands.remove(&key);
            self.permissions.remove(&key);
            self.console_only.remove(&key);
        }
    }
}

#[cfg(test)]
mod test {
    use crate::command::{commands::default_dispatcher, tree::CommandTree};
    use pumpkin_util::permission::PermissionLvl;
    #[test]
    fn test_dynamic_command() {
        let mut dispatcher = default_dispatcher();
        let tree = CommandTree::new(["test"], "test_desc");
        dispatcher.register(tree, PermissionLvl::Zero);
    }
}
