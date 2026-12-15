use std::sync::Arc;

use async_trait::async_trait;
use pumpkin_protocol::{client::play::RenderType, codec::var_int::VarInt};
use pumpkin_util::text::TextComponent;

use crate::{
    command::{
        CommandError, CommandExecutor, CommandSender,
        args::{
            ConsumedArgs, FindArg, bounded_num::BoundedNumArgumentConsumer,
            simple::SimpleArgConsumer, textcomponent::TextComponentArgConsumer,
        },
        tree::{
            CommandTree,
            builder::{argument, literal},
        },
    },
    server::Server,
    world::{
        World,
        scoreboard::{ScoreboardObjective, ScoreboardScore},
    },
};

const NAMES: [&str; 1] = ["scoreboard"];
const DESCRIPTION: &str = "Manages scoreboard objectives and player scores.";

const ARG_OBJECTIVE: &str = "objective";
const ARG_CRITERIA: &str = "criteria";
const ARG_DISPLAY_NAME: &str = "displayName";
const ARG_SLOT: &str = "slot";
const ARG_TARGETS: &str = "targets";
const ARG_SCORE: &str = "score";

fn cmd_err(msg: impl Into<String>) -> CommandError {
    CommandError::GeneralCommandIssue(msg.into())
}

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
        .ok_or_else(|| cmd_err("No world loaded"))
}

async fn resolve_holders(
    sender: &CommandSender,
    server: &Server,
    raw: &str,
) -> Result<Vec<String>, CommandError> {
    match raw {
        "@s" => {
            if let Some(player) = sender.as_player() {
                Ok(vec![player.gameprofile.name.clone()])
            } else {
                Err(cmd_err("No player was found"))
            }
        }
        "@a" => {
            let names: Vec<String> = server
                .get_all_players()
                .await
                .into_iter()
                .map(|p| p.gameprofile.name.clone())
                .collect();
            if names.is_empty() {
                return Err(cmd_err("No player was found"));
            }
            Ok(names)
        }
        "@r" => {
            let Some(player) = server.get_random_player().await else {
                return Err(cmd_err("No player was found"));
            };
            Ok(vec![player.gameprofile.name.clone()])
        }
        "@p" => {
            if let Some(player) = sender.as_player() {
                Ok(vec![player.gameprofile.name.clone()])
            } else if let Some(player) = server.get_all_players().await.into_iter().next() {
                Ok(vec![player.gameprofile.name.clone()])
            } else {
                Err(cmd_err("No player was found"))
            }
        }
        other => Ok(vec![other.to_string()]),
    }
}

fn parse_display_slot(slot: &str) -> Option<i32> {
    match slot {
        "list" => Some(0),
        "sidebar" => Some(1),
        "below_name" | "belowName" => Some(2),
        "sidebar.team.black" => Some(3),
        "sidebar.team.dark_blue" => Some(4),
        "sidebar.team.dark_green" => Some(5),
        "sidebar.team.dark_aqua" => Some(6),
        "sidebar.team.dark_red" => Some(7),
        "sidebar.team.dark_purple" => Some(8),
        "sidebar.team.gold" => Some(9),
        "sidebar.team.gray" => Some(10),
        "sidebar.team.dark_gray" => Some(11),
        "sidebar.team.blue" => Some(12),
        "sidebar.team.green" => Some(13),
        "sidebar.team.aqua" => Some(14),
        "sidebar.team.red" => Some(15),
        "sidebar.team.light_purple" => Some(16),
        "sidebar.team.yellow" => Some(17),
        "sidebar.team.white" => Some(18),
        _ => None,
    }
}

struct ObjectivesListExecutor;

#[async_trait]
impl CommandExecutor for ObjectivesListExecutor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        _args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let world = target_world(sender, server).await?;
        let names = world.scoreboard.lock().await.objective_names();
        if names.is_empty() {
            sender
                .send_message(TextComponent::translate(
                    "commands.scoreboard.objectives.list.empty",
                    [],
                ))
                .await;
        } else {
            sender
                .send_message(TextComponent::translate(
                    "commands.scoreboard.objectives.list.success",
                    [
                        TextComponent::text(names.len().to_string()),
                        TextComponent::text(names.join(", ")),
                    ],
                ))
                .await;
        }
        Ok(())
    }
}

struct ObjectivesAddExecutor(bool);

#[async_trait]
impl CommandExecutor for ObjectivesAddExecutor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let name = SimpleArgConsumer::find_arg(args, ARG_OBJECTIVE)?;
        let criteria = SimpleArgConsumer::find_arg(args, ARG_CRITERIA)?;
        let display_name = if self.0 {
            TextComponentArgConsumer::find_arg(args, ARG_DISPLAY_NAME)?
        } else {
            TextComponent::text(name.to_string())
        };
        let render_type = if matches!(criteria, "health" | "minecraft.custom:minecraft.health") {
            RenderType::Hearts
        } else {
            RenderType::Integer
        };
        let world = target_world(sender, server).await?;
        let created = world
            .scoreboard
            .lock()
            .await
            .create_objective(
                &world,
                ScoreboardObjective::new(name, display_name.clone(), render_type, None),
            )
            .await;
        if !created {
            return Err(cmd_err(format!(
                "An objective named '{name}' already exists"
            )));
        }
        sender
            .send_message(TextComponent::translate(
                "commands.scoreboard.objectives.add.success",
                [display_name],
            ))
            .await;
        Ok(())
    }
}

struct ObjectivesRemoveExecutor;

#[async_trait]
impl CommandExecutor for ObjectivesRemoveExecutor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let name = SimpleArgConsumer::find_arg(args, ARG_OBJECTIVE)?;
        let world = target_world(sender, server).await?;
        let removed = world
            .scoreboard
            .lock()
            .await
            .remove_objective(&world, name)
            .await;
        if !removed {
            return Err(cmd_err(format!("Unknown scoreboard objective '{name}'")));
        }
        sender
            .send_message(TextComponent::translate(
                "commands.scoreboard.objectives.remove.success",
                [TextComponent::text(name.to_string())],
            ))
            .await;
        Ok(())
    }
}

struct ObjectivesSetDisplayExecutor(bool);

#[async_trait]
impl CommandExecutor for ObjectivesSetDisplayExecutor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let slot_name = SimpleArgConsumer::find_arg(args, ARG_SLOT)?;
        let Some(slot_id) = parse_display_slot(slot_name) else {
            return Err(cmd_err(format!("Unknown display slot '{slot_name}'")));
        };
        let objective = if self.0 {
            Some(SimpleArgConsumer::find_arg(args, ARG_OBJECTIVE)?.to_string())
        } else {
            None
        };
        let world = target_world(sender, server).await?;
        let updated = world
            .scoreboard
            .lock()
            .await
            .set_display_slot_raw(&world, slot_id, objective.clone())
            .await;
        if !updated {
            return Err(cmd_err(format!(
                "Unknown scoreboard objective '{}'",
                objective.unwrap_or_default()
            )));
        }
        if let Some(obj) = objective {
            sender
                .send_message(TextComponent::translate(
                    "commands.scoreboard.objectives.display.set",
                    [
                        TextComponent::text(slot_name.to_string()),
                        TextComponent::text(obj),
                    ],
                ))
                .await;
        } else {
            sender
                .send_message(TextComponent::translate(
                    "commands.scoreboard.objectives.display.cleared",
                    [TextComponent::text(slot_name.to_string())],
                ))
                .await;
        }
        Ok(())
    }
}

struct PlayersGetExecutor;

#[async_trait]
impl CommandExecutor for PlayersGetExecutor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let raw_target = SimpleArgConsumer::find_arg(args, ARG_TARGETS)?;
        let objective = SimpleArgConsumer::find_arg(args, ARG_OBJECTIVE)?;
        let holders = resolve_holders(sender, server, raw_target).await?;
        let holder = holders.into_iter().next().unwrap_or_default();
        let world = target_world(sender, server).await?;
        let board = world.scoreboard.lock().await;
        if !board.has_objective(objective) {
            return Err(cmd_err(format!(
                "Unknown scoreboard objective '{objective}'"
            )));
        }
        let Some(value) = board.get_score(&holder, objective) else {
            return Err(cmd_err(format!(
                "Can't get value of {objective} for {holder}; none is set"
            )));
        };
        sender
            .send_message(TextComponent::translate(
                "commands.scoreboard.players.get.success",
                [
                    TextComponent::text(holder),
                    TextComponent::text(value.to_string()),
                    TextComponent::text(objective.to_string()),
                ],
            ))
            .await;
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum ScoreOp {
    Set,
    Add,
    Remove,
}

struct PlayersModifyExecutor(ScoreOp);

#[async_trait]
impl CommandExecutor for PlayersModifyExecutor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let raw_targets = SimpleArgConsumer::find_arg(args, ARG_TARGETS)?;
        let objective = SimpleArgConsumer::find_arg(args, ARG_OBJECTIVE)?;
        let Ok(amount) = BoundedNumArgumentConsumer::<i32>::find_arg(args, ARG_SCORE)? else {
            return Err(CommandError::InvalidConsumption(Some(ARG_SCORE.into())));
        };
        let holders = resolve_holders(sender, server, raw_targets).await?;
        let world = target_world(sender, server).await?;
        let mut board = world.scoreboard.lock().await;
        if !board.has_objective(objective) {
            return Err(cmd_err(format!(
                "Unknown scoreboard objective '{objective}'"
            )));
        }
        let mut last_value = amount;
        for holder in &holders {
            let current = board.get_score(holder, objective).unwrap_or(0);
            let next = match self.0 {
                ScoreOp::Set => amount,
                ScoreOp::Add => current.saturating_add(amount),
                ScoreOp::Remove => current.saturating_sub(amount),
            };
            last_value = next;
            board
                .update_score(
                    &world,
                    ScoreboardScore::new(holder.clone(), objective, VarInt(next), None, None),
                )
                .await;
        }
        drop(board);
        let key = match (self.0, holders.len() == 1) {
            (ScoreOp::Set, true) => "commands.scoreboard.players.set.success.single",
            (ScoreOp::Set, false) => "commands.scoreboard.players.set.success.multiple",
            (ScoreOp::Add, true) => "commands.scoreboard.players.add.success.single",
            (ScoreOp::Add, false) => "commands.scoreboard.players.add.success.multiple",
            (ScoreOp::Remove, true) => "commands.scoreboard.players.remove.success.single",
            (ScoreOp::Remove, false) => "commands.scoreboard.players.remove.success.multiple",
        };
        if holders.len() == 1 {
            let first_arg = match self.0 {
                ScoreOp::Set => TextComponent::text(objective.to_string()),
                ScoreOp::Add | ScoreOp::Remove => TextComponent::text(amount.to_string()),
            };
            let second_arg = match self.0 {
                ScoreOp::Set => TextComponent::text(holders[0].clone()),
                ScoreOp::Add | ScoreOp::Remove => TextComponent::text(objective.to_string()),
            };
            let third_arg = match self.0 {
                ScoreOp::Set => TextComponent::text(last_value.to_string()),
                ScoreOp::Add | ScoreOp::Remove => TextComponent::text(holders[0].clone()),
            };
            sender
                .send_message(TextComponent::translate(
                    key,
                    [first_arg, second_arg, third_arg],
                ))
                .await;
        } else {
            sender
                .send_message(TextComponent::translate(
                    key,
                    [
                        TextComponent::text(objective.to_string()),
                        TextComponent::text(holders.len().to_string()),
                        TextComponent::text(amount.to_string()),
                    ],
                ))
                .await;
        }
        Ok(())
    }
}

struct PlayersResetExecutor(bool);

#[async_trait]
impl CommandExecutor for PlayersResetExecutor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let raw_targets = SimpleArgConsumer::find_arg(args, ARG_TARGETS)?;
        let objective = if self.0 {
            Some(SimpleArgConsumer::find_arg(args, ARG_OBJECTIVE)?)
        } else {
            None
        };
        let holders = resolve_holders(sender, server, raw_targets).await?;
        let world = target_world(sender, server).await?;
        let mut board = world.scoreboard.lock().await;
        for holder in &holders {
            board.reset_score(&world, holder, objective).await;
        }
        drop(board);
        if let Some(obj) = objective {
            sender
                .send_message(TextComponent::translate(
                    if holders.len() == 1 {
                        "commands.scoreboard.players.reset.specific.single"
                    } else {
                        "commands.scoreboard.players.reset.specific.multiple"
                    },
                    [
                        TextComponent::text(obj.to_string()),
                        TextComponent::text(if holders.len() == 1 {
                            holders[0].clone()
                        } else {
                            holders.len().to_string()
                        }),
                    ],
                ))
                .await;
        } else {
            sender
                .send_message(TextComponent::translate(
                    if holders.len() == 1 {
                        "commands.scoreboard.players.reset.all.single"
                    } else {
                        "commands.scoreboard.players.reset.all.multiple"
                    },
                    [TextComponent::text(if holders.len() == 1 {
                        holders[0].clone()
                    } else {
                        holders.len().to_string()
                    })],
                ))
                .await;
        }
        Ok(())
    }
}

fn score_consumer() -> BoundedNumArgumentConsumer<i32> {
    BoundedNumArgumentConsumer::new().name(ARG_SCORE)
}

pub fn init_command_tree() -> CommandTree {
    CommandTree::new(NAMES, DESCRIPTION)
        .then(
            literal("objectives")
                .then(literal("list").execute(ObjectivesListExecutor))
                .then(
                    literal("add").then(
                        argument(ARG_OBJECTIVE, SimpleArgConsumer).then(
                            argument(ARG_CRITERIA, SimpleArgConsumer)
                                .execute(ObjectivesAddExecutor(false))
                                .then(
                                    argument(ARG_DISPLAY_NAME, TextComponentArgConsumer)
                                        .execute(ObjectivesAddExecutor(true)),
                                ),
                        ),
                    ),
                )
                .then(literal("remove").then(
                    argument(ARG_OBJECTIVE, SimpleArgConsumer).execute(ObjectivesRemoveExecutor),
                ))
                .then(
                    literal("setdisplay").then(
                        argument(ARG_SLOT, SimpleArgConsumer)
                            .execute(ObjectivesSetDisplayExecutor(false))
                            .then(
                                argument(ARG_OBJECTIVE, SimpleArgConsumer)
                                    .execute(ObjectivesSetDisplayExecutor(true)),
                            ),
                    ),
                ),
        )
        .then(
            literal("players")
                .then(literal("get").then(
                    argument(ARG_TARGETS, SimpleArgConsumer).then(
                        argument(ARG_OBJECTIVE, SimpleArgConsumer).execute(PlayersGetExecutor),
                    ),
                ))
                .then(
                    literal("set").then(
                        argument(ARG_TARGETS, SimpleArgConsumer).then(
                            argument(ARG_OBJECTIVE, SimpleArgConsumer).then(
                                argument(ARG_SCORE, score_consumer())
                                    .execute(PlayersModifyExecutor(ScoreOp::Set)),
                            ),
                        ),
                    ),
                )
                .then(
                    literal("add").then(
                        argument(ARG_TARGETS, SimpleArgConsumer).then(
                            argument(ARG_OBJECTIVE, SimpleArgConsumer).then(
                                argument(ARG_SCORE, score_consumer())
                                    .execute(PlayersModifyExecutor(ScoreOp::Add)),
                            ),
                        ),
                    ),
                )
                .then(
                    literal("remove").then(
                        argument(ARG_TARGETS, SimpleArgConsumer).then(
                            argument(ARG_OBJECTIVE, SimpleArgConsumer).then(
                                argument(ARG_SCORE, score_consumer())
                                    .execute(PlayersModifyExecutor(ScoreOp::Remove)),
                            ),
                        ),
                    ),
                )
                .then(
                    literal("reset").then(
                        argument(ARG_TARGETS, SimpleArgConsumer)
                            .execute(PlayersResetExecutor(false))
                            .then(
                                argument(ARG_OBJECTIVE, SimpleArgConsumer)
                                    .execute(PlayersResetExecutor(true)),
                            ),
                    ),
                ),
        )
}
