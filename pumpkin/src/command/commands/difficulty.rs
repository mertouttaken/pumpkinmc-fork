use std::sync::{Arc, atomic::Ordering::Relaxed};

use async_trait::async_trait;
use pumpkin_protocol::client::play::CChangeDifficulty;
use pumpkin_util::text::TextComponent;

use crate::{
    command::{
        CommandError, CommandExecutor, CommandSender,
        args::ConsumedArgs,
        tree::{CommandTree, builder::literal},
    },
    server::Server,
    world::World,
};

const NAMES: [&str; 1] = ["difficulty"];
const DESCRIPTION: &str = "Sets or queries the world difficulty.";

async fn target_world(sender: &CommandSender, server: &Server) -> Result<Arc<World>, CommandError> {
    if let Some(world) = sender.world().await {
        return Ok(world);
    }
    server
        .worlds
        .read()
        .await
        .first()
        .cloned()
        .ok_or_else(|| CommandError::GeneralCommandIssue("No world loaded".into()))
}

fn difficulty_translation_key(diff: u8) -> &'static str {
    match diff {
        0 => "options.difficulty.peaceful",
        1 => "options.difficulty.easy",
        3 => "options.difficulty.hard",
        _ => "options.difficulty.normal",
    }
}

struct DifficultyQueryExecutor;

#[async_trait]
impl CommandExecutor for DifficultyQueryExecutor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        _args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let world = target_world(sender, server).await?;
        let current = world.difficulty.load(Relaxed);
        sender
            .send_message(TextComponent::translate(
                "commands.difficulty.query",
                [TextComponent::translate(
                    difficulty_translation_key(current),
                    [],
                )],
            ))
            .await;
        Ok(())
    }
}

struct DifficultySetExecutor(u8);

#[async_trait]
impl CommandExecutor for DifficultySetExecutor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        _args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let world = target_world(sender, server).await?;
        let current = world.difficulty.load(Relaxed);
        if current == self.0 {
            return Err(CommandError::GeneralCommandIssue(format!(
                "The difficulty didn't change; it is already set to {}",
                match self.0 {
                    0 => "peaceful",
                    1 => "easy",
                    3 => "hard",
                    _ => "normal",
                }
            )));
        }
        world.difficulty.store(self.0, Relaxed);
        let locked = world.difficulty_locked.load(Relaxed);
        world
            .broadcast_packet_all(&CChangeDifficulty::new(self.0, locked))
            .await;
        sender
            .send_message(TextComponent::translate(
                "commands.difficulty.success",
                [TextComponent::translate(
                    difficulty_translation_key(self.0),
                    [],
                )],
            ))
            .await;
        Ok(())
    }
}

pub fn init_command_tree() -> CommandTree {
    CommandTree::new(NAMES, DESCRIPTION)
        .execute(DifficultyQueryExecutor)
        .then(literal("peaceful").execute(DifficultySetExecutor(0)))
        .then(literal("easy").execute(DifficultySetExecutor(1)))
        .then(literal("normal").execute(DifficultySetExecutor(2)))
        .then(literal("hard").execute(DifficultySetExecutor(3)))
}
