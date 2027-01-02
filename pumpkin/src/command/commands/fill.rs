use crate::command::args::block::BlockArgumentConsumer;
use crate::command::args::position_block::BlockPosArgumentConsumer;
use crate::command::args::{ConsumedArgs, FindArg};
use crate::command::tree::CommandTree;
use crate::command::tree::builder::{argument, literal};
use crate::command::{CommandError, CommandExecutor, CommandSender};
use crate::world::BlockFlags;

use async_trait::async_trait;
use pumpkin_data::block::Block;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::text::TextComponent;

const NAMES: [&str; 1] = ["fill"];

const DESCRIPTION: &str = "Fills all or parts of a region with a specific block.";

const ARG_BLOCK: &str = "block";
const ARG_FROM: &str = "from";
const ARG_TO: &str = "to";

#[derive(Clone, Copy, Default)]
enum Mode {
    /// Destroys blocks with particles and item drops
    Destroy,
    /// Leaves only the outer layer of blocks, removes the inner ones (creates a hollow space)
    Hollow,
    /// Only replaces air blocks, keeping non-air blocks unchanged
    Keep,
    /// Like Hollow but doesn't replace inner blocks with air, just the outline
    Outline,
    /// Replaces all blocks with the new block state, without particles
    #[default]
    Replace,
}

struct Executor(Mode);

#[allow(clippy::too_many_lines)]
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
        let from = BlockPosArgumentConsumer::find_arg(args, ARG_FROM)?;
        let to = BlockPosArgumentConsumer::find_arg(args, ARG_TO)?;
        let mode = self.0;

        let start_x = from.0.x.min(to.0.x);
        let start_y = from.0.y.min(to.0.y);
        let start_z = from.0.z.min(to.0.z);

        let end_x = from.0.x.max(to.0.x);
        let end_y = from.0.y.max(to.0.y);
        let end_z = from.0.z.max(to.0.z);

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
        let volume = [(start_x, end_x), (start_y, end_y), (start_z, end_z)]
            .into_iter()
            .map(|(a, b)| u128::from(a.abs_diff(b)) + 1)
            .product::<u128>();
        let limit = world
            .gamerules
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .command_modification_block_limit
            .max(0);
        if volume > limit as u128 {
            sender
                .send_message(TextComponent::translate(
                    "commands.fill.toobig",
                    [
                        TextComponent::text(limit.to_string()),
                        TextComponent::text(volume.to_string()),
                    ],
                ))
                .await;
            return Ok(());
        }
        if !world.valid_height(start_y)
            || !world.valid_height(end_y)
            || start_x < -30_000_000
            || end_x >= 30_000_000
            || start_z < -30_000_000
            || end_z >= 30_000_000
        {
            sender
                .send_message(TextComponent::translate("argument.pos.outofworld", []))
                .await;
            return Ok(());
        }
        let mut placed_blocks = 0;
        for x in start_x..=end_x {
            for y in start_y..=end_y {
                for z in start_z..=end_z {
                    let edge = x == start_x
                        || x == end_x
                        || y == start_y
                        || y == end_y
                        || z == start_z
                        || z == end_z;
                    if !edge && matches!(mode, Mode::Outline) {
                        continue;
                    }
                    let pos = BlockPos::new(x, y, z);
                    let Ok(old) = world.get_block_state(&pos).await else {
                        continue;
                    };
                    if matches!(mode, Mode::Keep) && !old.air {
                        continue;
                    }
                    let target = if !edge && matches!(mode, Mode::Hollow) {
                        Block::AIR.default_state_id
                    } else {
                        block_state_id
                    };
                    let destroyed = matches!(mode, Mode::Destroy)
                        && !old.air
                        && world
                            .break_if_unchanged(&pos, None, BlockFlags::NOTIFY_ALL, Some(old.id))
                            .await;
                    if destroyed {
                        world
                            .set_block_state(&pos, target, BlockFlags::NOTIFY_ALL)
                            .await;
                        placed_blocks += 1;
                    } else if !matches!(mode, Mode::Destroy) || old.air {
                        if old.id != target
                            && world
                                .replace_block_state(&pos, old.id, target, BlockFlags::NOTIFY_ALL)
                                .await
                        {
                            placed_blocks += 1;
                        }
                    }
                }
            }
        }
        if placed_blocks == 0 {
            sender
                .send_message(TextComponent::translate("commands.fill.failed", []))
                .await;
            return Ok(());
        }

        sender
            .send_message(TextComponent::translate(
                "commands.fill.success",
                [TextComponent::text(placed_blocks.to_string())],
            ))
            .await;

        Ok(())
    }
}

pub fn init_command_tree() -> CommandTree {
    CommandTree::new(NAMES, DESCRIPTION).then(
        argument(ARG_FROM, BlockPosArgumentConsumer).then(
            argument(ARG_TO, BlockPosArgumentConsumer).then(
                argument(ARG_BLOCK, BlockArgumentConsumer)
                    .then(literal("destroy").execute(Executor(Mode::Destroy)))
                    .then(literal("hollow").execute(Executor(Mode::Hollow)))
                    .then(literal("keep").execute(Executor(Mode::Keep)))
                    .then(literal("outline").execute(Executor(Mode::Outline)))
                    .then(literal("replace").execute(Executor(Mode::Replace)))
                    .execute(Executor(Mode::Replace)),
            ),
        ),
    )
}
