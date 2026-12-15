use std::sync::Arc;

use async_trait::async_trait;
use pumpkin_protocol::{client::play::TeamInfo, codec::var_int::VarInt};
use pumpkin_util::text::TextComponent;

use crate::{
    command::{
        CommandError, CommandExecutor, CommandSender,
        args::{
            ConsumedArgs, FindArg, bool::BoolArgConsumer, simple::SimpleArgConsumer,
            textcomponent::TextComponentArgConsumer,
        },
        tree::{
            CommandTree,
            builder::{argument, literal},
        },
    },
    server::Server,
    world::World,
};

const NAMES: [&str; 1] = ["team"];
const DESCRIPTION: &str = "Manages scoreboard teams.";

const ARG_TEAM: &str = "team";
const ARG_DISPLAY_NAME: &str = "displayName";
const ARG_MEMBERS: &str = "members";
const ARG_VALUE: &str = "value";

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

async fn resolve_members(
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

fn parse_team_color(color: &str) -> Option<i32> {
    match color {
        "black" => Some(0),
        "dark_blue" => Some(1),
        "dark_green" => Some(2),
        "dark_aqua" => Some(3),
        "dark_red" => Some(4),
        "dark_purple" => Some(5),
        "gold" => Some(6),
        "gray" => Some(7),
        "dark_gray" => Some(8),
        "blue" => Some(9),
        "green" => Some(10),
        "aqua" => Some(11),
        "red" => Some(12),
        "light_purple" => Some(13),
        "yellow" => Some(14),
        "white" => Some(15),
        "reset" => Some(21),
        _ => None,
    }
}

fn team_not_found(name: &str) -> CommandError {
    cmd_err(format!("Unknown team '{name}'"))
}

struct TeamListExecutor(bool);

#[async_trait]
impl CommandExecutor for TeamListExecutor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let world = target_world(sender, server).await?;
        let board = world.scoreboard.lock().await;
        if self.0 {
            let team = SimpleArgConsumer::find_arg(args, ARG_TEAM)?;
            let Some(members) = board.team_members(team) else {
                return Err(team_not_found(team));
            };
            if members.is_empty() {
                sender
                    .send_message(TextComponent::translate(
                        "commands.team.list.members.empty",
                        [TextComponent::text(team.to_string())],
                    ))
                    .await;
            } else {
                sender
                    .send_message(TextComponent::translate(
                        "commands.team.list.members.success",
                        [
                            TextComponent::text(team.to_string()),
                            TextComponent::text(members.len().to_string()),
                            TextComponent::text(members.join(", ")),
                        ],
                    ))
                    .await;
            }
        } else {
            let teams = board.team_names();
            if teams.is_empty() {
                sender
                    .send_message(TextComponent::translate(
                        "commands.team.list.teams.empty",
                        [],
                    ))
                    .await;
            } else {
                sender
                    .send_message(TextComponent::translate(
                        "commands.team.list.teams.success",
                        [
                            TextComponent::text(teams.len().to_string()),
                            TextComponent::text(teams.join(", ")),
                        ],
                    ))
                    .await;
            }
        }
        Ok(())
    }
}

struct TeamAddExecutor(bool);

#[async_trait]
impl CommandExecutor for TeamAddExecutor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let name = SimpleArgConsumer::find_arg(args, ARG_TEAM)?;
        let display_name = if self.0 {
            TextComponentArgConsumer::find_arg(args, ARG_DISPLAY_NAME)?
        } else {
            TextComponent::text(name.to_string())
        };
        let info = TeamInfo {
            display_name: display_name.clone(),
            friendly_flags: 0x03,
            name_tag_visibility: "always".to_string(),
            collision_rule: "always".to_string(),
            color: VarInt(21),
            prefix: TextComponent::text(""),
            suffix: TextComponent::text(""),
        };
        let world = target_world(sender, server).await?;
        let created = world
            .scoreboard
            .lock()
            .await
            .create_team(&world, name.to_string(), info, Vec::new())
            .await;
        if !created {
            return Err(cmd_err(format!(
                "A team with the name '{name}' already exists"
            )));
        }
        sender
            .send_message(TextComponent::translate(
                "commands.team.add.success",
                [display_name],
            ))
            .await;
        Ok(())
    }
}

struct TeamRemoveExecutor;

#[async_trait]
impl CommandExecutor for TeamRemoveExecutor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let name = SimpleArgConsumer::find_arg(args, ARG_TEAM)?;
        let world = target_world(sender, server).await?;
        let removed = world
            .scoreboard
            .lock()
            .await
            .remove_team(&world, name)
            .await;
        if !removed {
            return Err(team_not_found(name));
        }
        sender
            .send_message(TextComponent::translate(
                "commands.team.remove.success",
                [TextComponent::text(name.to_string())],
            ))
            .await;
        Ok(())
    }
}

struct TeamEmptyExecutor;

#[async_trait]
impl CommandExecutor for TeamEmptyExecutor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let name = SimpleArgConsumer::find_arg(args, ARG_TEAM)?;
        let world = target_world(sender, server).await?;
        let Some(count) = world.scoreboard.lock().await.empty_team(&world, name).await else {
            return Err(team_not_found(name));
        };
        sender
            .send_message(TextComponent::translate(
                "commands.team.empty.success",
                [
                    TextComponent::text(count.to_string()),
                    TextComponent::text(name.to_string()),
                ],
            ))
            .await;
        Ok(())
    }
}

struct TeamJoinExecutor(bool);

#[async_trait]
impl CommandExecutor for TeamJoinExecutor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let team = SimpleArgConsumer::find_arg(args, ARG_TEAM)?;
        let members = if self.0 {
            let raw = SimpleArgConsumer::find_arg(args, ARG_MEMBERS)?;
            resolve_members(sender, server, raw).await?
        } else if let Some(player) = sender.as_player() {
            vec![player.gameprofile.name.clone()]
        } else {
            return Err(cmd_err("No player was found"));
        };
        let world = target_world(sender, server).await?;
        let ok = world
            .scoreboard
            .lock()
            .await
            .add_team_members(&world, team, &members)
            .await;
        if !ok {
            return Err(team_not_found(team));
        }
        sender
            .send_message(TextComponent::translate(
                if members.len() == 1 {
                    "commands.team.join.success.single"
                } else {
                    "commands.team.join.success.multiple"
                },
                [
                    TextComponent::text(if members.len() == 1 {
                        members[0].clone()
                    } else {
                        members.len().to_string()
                    }),
                    TextComponent::text(team.to_string()),
                ],
            ))
            .await;
        Ok(())
    }
}

struct TeamLeaveExecutor;

#[async_trait]
impl CommandExecutor for TeamLeaveExecutor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let raw = SimpleArgConsumer::find_arg(args, ARG_MEMBERS)?;
        let members = resolve_members(sender, server, raw).await?;
        let world = target_world(sender, server).await?;
        let removed = world
            .scoreboard
            .lock()
            .await
            .leave_team(&world, &members)
            .await;
        sender
            .send_message(TextComponent::translate(
                if removed == 1 {
                    "commands.team.leave.success.single"
                } else {
                    "commands.team.leave.success.multiple"
                },
                [TextComponent::text(if members.len() == 1 {
                    members[0].clone()
                } else {
                    removed.to_string()
                })],
            ))
            .await;
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum TeamOption {
    DisplayName,
    Prefix,
    Suffix,
    Color,
    FriendlyFire,
    SeeFriendlyInvisibles,
    NametagVisibility,
    CollisionRule,
}

struct TeamModifyExecutor(TeamOption);

#[async_trait]
impl CommandExecutor for TeamModifyExecutor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let team = SimpleArgConsumer::find_arg(args, ARG_TEAM)?;
        let world = target_world(sender, server).await?;
        let mut board = world.scoreboard.lock().await;
        let Some(mut info) = board.get_team_info(team) else {
            return Err(team_not_found(team));
        };
        let label = match self.0 {
            TeamOption::DisplayName => {
                info.display_name = TextComponentArgConsumer::find_arg(args, ARG_VALUE)?;
                "displayName"
            }
            TeamOption::Prefix => {
                info.prefix = TextComponentArgConsumer::find_arg(args, ARG_VALUE)?;
                "prefix"
            }
            TeamOption::Suffix => {
                info.suffix = TextComponentArgConsumer::find_arg(args, ARG_VALUE)?;
                "suffix"
            }
            TeamOption::Color => {
                let raw = SimpleArgConsumer::find_arg(args, ARG_VALUE)?;
                let Some(color_id) = parse_team_color(raw) else {
                    return Err(cmd_err(format!("Unknown color '{raw}'")));
                };
                info.color = VarInt(color_id);
                "color"
            }
            TeamOption::FriendlyFire => {
                let enabled = BoolArgConsumer::find_arg(args, ARG_VALUE)?;
                if enabled {
                    info.friendly_flags |= 0x01;
                } else {
                    info.friendly_flags &= !0x01;
                }
                "friendlyFire"
            }
            TeamOption::SeeFriendlyInvisibles => {
                let enabled = BoolArgConsumer::find_arg(args, ARG_VALUE)?;
                if enabled {
                    info.friendly_flags |= 0x02;
                } else {
                    info.friendly_flags &= !0x02;
                }
                "seeFriendlyInvisibles"
            }
            TeamOption::NametagVisibility => {
                let raw = SimpleArgConsumer::find_arg(args, ARG_VALUE)?;
                if !matches!(
                    raw,
                    "always" | "never" | "hideForOtherTeams" | "hideForOwnTeam"
                ) {
                    return Err(cmd_err(format!("Invalid nametagVisibility: {raw}")));
                }
                info.name_tag_visibility = raw.to_string();
                "nametagVisibility"
            }
            TeamOption::CollisionRule => {
                let raw = SimpleArgConsumer::find_arg(args, ARG_VALUE)?;
                if !matches!(raw, "always" | "never" | "pushOtherTeams" | "pushOwnTeam") {
                    return Err(cmd_err(format!("Invalid collisionRule: {raw}")));
                }
                info.collision_rule = raw.to_string();
                "collisionRule"
            }
        };
        board.update_team(&world, team, info).await;
        drop(board);
        sender
            .send_message(TextComponent::text(format!(
                "Updated team {team} option {label}"
            )))
            .await;
        Ok(())
    }
}

pub fn init_command_tree() -> CommandTree {
    CommandTree::new(NAMES, DESCRIPTION)
        .then(
            literal("list")
                .execute(TeamListExecutor(false))
                .then(argument(ARG_TEAM, SimpleArgConsumer).execute(TeamListExecutor(true))),
        )
        .then(
            literal("add").then(
                argument(ARG_TEAM, SimpleArgConsumer)
                    .execute(TeamAddExecutor(false))
                    .then(
                        argument(ARG_DISPLAY_NAME, TextComponentArgConsumer)
                            .execute(TeamAddExecutor(true)),
                    ),
            ),
        )
        .then(
            literal("remove")
                .then(argument(ARG_TEAM, SimpleArgConsumer).execute(TeamRemoveExecutor)),
        )
        .then(
            literal("empty").then(argument(ARG_TEAM, SimpleArgConsumer).execute(TeamEmptyExecutor)),
        )
        .then(
            literal("join").then(
                argument(ARG_TEAM, SimpleArgConsumer)
                    .execute(TeamJoinExecutor(false))
                    .then(argument(ARG_MEMBERS, SimpleArgConsumer).execute(TeamJoinExecutor(true))),
            ),
        )
        .then(
            literal("leave")
                .then(argument(ARG_MEMBERS, SimpleArgConsumer).execute(TeamLeaveExecutor)),
        )
        .then(
            literal("modify").then(
                argument(ARG_TEAM, SimpleArgConsumer)
                    .then(
                        literal("displayName").then(
                            argument(ARG_VALUE, TextComponentArgConsumer)
                                .execute(TeamModifyExecutor(TeamOption::DisplayName)),
                        ),
                    )
                    .then(
                        literal("prefix").then(
                            argument(ARG_VALUE, TextComponentArgConsumer)
                                .execute(TeamModifyExecutor(TeamOption::Prefix)),
                        ),
                    )
                    .then(
                        literal("suffix").then(
                            argument(ARG_VALUE, TextComponentArgConsumer)
                                .execute(TeamModifyExecutor(TeamOption::Suffix)),
                        ),
                    )
                    .then(
                        literal("color").then(
                            argument(ARG_VALUE, SimpleArgConsumer)
                                .execute(TeamModifyExecutor(TeamOption::Color)),
                        ),
                    )
                    .then(
                        literal("friendlyFire").then(
                            argument(ARG_VALUE, BoolArgConsumer)
                                .execute(TeamModifyExecutor(TeamOption::FriendlyFire)),
                        ),
                    )
                    .then(
                        literal("seeFriendlyInvisibles").then(
                            argument(ARG_VALUE, BoolArgConsumer)
                                .execute(TeamModifyExecutor(TeamOption::SeeFriendlyInvisibles)),
                        ),
                    )
                    .then(
                        literal("nametagVisibility").then(
                            argument(ARG_VALUE, SimpleArgConsumer)
                                .execute(TeamModifyExecutor(TeamOption::NametagVisibility)),
                        ),
                    )
                    .then(
                        literal("collisionRule").then(
                            argument(ARG_VALUE, SimpleArgConsumer)
                                .execute(TeamModifyExecutor(TeamOption::CollisionRule)),
                        ),
                    ),
            ),
        )
}
