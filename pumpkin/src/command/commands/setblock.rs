use async_trait::async_trait;
use pumpkin_util::text::TextComponent;

use crate::command::args::block::BlockArgumentConsumer;
use crate::command::args::position_block::BlockPosArgumentConsumer;
use crate::command::args::{ConsumedArgs, FindArg};
use crate::command::tree::CommandTree;
use crate::command::tree::builder::{argument, literal};
use crate::command::{CommandError, CommandExecutor, CommandSender};
use crate::world::BlockFlags;

const NAMES: [&str; 1] = ["setblock"];

const DESCRIPTION: &str = "Place a block.";

const ARG_BLOCK: &str = "block";
const ARG_BLOCK_POS: &str = "pos";

#[derive(Clone, Copy)]
enum Mode {
    /// with particles + item drops
    Destroy,

    /// only replaces air
    Keep,

    /// default; without particles
    Replace,
}

struct Executor(Mode);

#[async_trait]
impl CommandExecutor for Executor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &crate::server::Server,
        args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let block = BlockArgumentConsumer::find_arg(args, ARG_BLOCK)?;
        let block_state_id = block.default_state_id;
        let pos = BlockPosArgumentConsumer::find_arg(args, ARG_BLOCK_POS)?;
        let mode = self.0;
        let world = match sender.world().await {
            Some(world) => world,
            None => server
                .worlds
                .read()
                .await
                .first()
                .cloned()
                .ok_or(CommandError::InvalidRequirement)?,
        };
        if !world.valid_height(pos.0.y)
            || !(-30_000_000..30_000_000).contains(&pos.0.x)
            || !(-30_000_000..30_000_000).contains(&pos.0.z)
        {
            sender
                .send_message(TextComponent::translate("argument.pos.outofworld", []))
                .await;
            return Ok(());
        }
        let old = world
            .get_block_state(&pos)
            .await
            .map_err(|e| CommandError::OtherPumpkin(e.into()))?;
        let success = match mode {
            Mode::Keep if !old.air => false,
            Mode::Destroy if !old.air => {
                if world
                    .break_if_unchanged(&pos, None, BlockFlags::NOTIFY_ALL, Some(old.id))
                    .await
                {
                    world
                        .set_block_state(&pos, block_state_id, BlockFlags::NOTIFY_ALL)
                        .await;
                    true
                } else {
                    false
                }
            }
            _ => {
                old.id != block_state_id
                    && world
                        .replace_block_state(&pos, old.id, block_state_id, BlockFlags::NOTIFY_ALL)
                        .await
            }
        };

        sender
            .send_message(if success {
                TextComponent::translate(
                    "commands.setblock.success",
                    [
                        TextComponent::text(pos.0.x.to_string()),
                        TextComponent::text(pos.0.y.to_string()),
                        TextComponent::text(pos.0.z.to_string()),
                    ],
                )
            } else {
                TextComponent::translate("commands.setblock.failed", [])
            })
            .await;

        Ok(())
    }
}

pub fn init_command_tree() -> CommandTree {
    CommandTree::new(NAMES, DESCRIPTION).then(
        argument(ARG_BLOCK_POS, BlockPosArgumentConsumer).then(
            argument(ARG_BLOCK, BlockArgumentConsumer)
                .then(literal("replace").execute(Executor(Mode::Replace)))
                .then(literal("destroy").execute(Executor(Mode::Destroy)))
                .then(literal("keep").execute(Executor(Mode::Keep)))
                .execute(Executor(Mode::Replace)),
        ),
    )
}
