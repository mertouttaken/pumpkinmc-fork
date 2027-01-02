use std::sync::Arc;

use async_trait::async_trait;
use pumpkin_protocol::client::play::{CGameEvent, GameEvent};
use pumpkin_util::text::TextComponent;

use crate::{
    command::{
        CommandError, CommandExecutor, CommandSender,
        args::{
            ConsumedArgs, FindArg, bool::BoolArgConsumer, bounded_num::BoundedNumArgumentConsumer,
        },
        tree::{
            CommandTree,
            builder::{argument, literal},
        },
    },
    server::Server,
    world::{
        World,
        gamerules::{BOOL_RULES, INT_RULES},
    },
};

const NAMES: [&str; 1] = ["gamerule"];
const DESCRIPTION: &str = "Sets or queries a game rule value.";
const ARG_VALUE: &str = "value";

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

struct QueryRuleExecutor(&'static str);

#[async_trait]
impl CommandExecutor for QueryRuleExecutor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        _args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let world = target_world(sender, server).await?;
        let Some(value) = world
            .gamerules
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(self.0)
        else {
            return Err(CommandError::GeneralCommandIssue(format!(
                "Unknown game rule '{}'",
                self.0
            )));
        };
        sender
            .send_message(TextComponent::translate(
                "commands.gamerule.query",
                [
                    TextComponent::text(self.0),
                    TextComponent::text(value.to_string()),
                ],
            ))
            .await;
        Ok(())
    }
}

struct SetBoolRuleExecutor(&'static str);

#[async_trait]
impl CommandExecutor for SetBoolRuleExecutor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let value = BoolArgConsumer::find_arg(args, ARG_VALUE)?;
        let world = target_world(sender, server).await?;
        let updated = world
            .gamerules
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .set_bool(self.0, value);
        if !updated {
            return Err(CommandError::GeneralCommandIssue(format!(
                "Unknown game rule '{}'",
                self.0
            )));
        }

        for world in server.worlds.read().await.clone() {
            match self.0 {
                "reducedDebugInfo" => {
                    let players = world
                        .players
                        .read()
                        .await
                        .values()
                        .cloned()
                        .collect::<Vec<_>>();
                    for player in players {
                        player
                            .client
                            .enqueue_packet(&pumpkin_protocol::client::play::CEntityStatus::new(
                                player.living_entity.entity.entity_id,
                                if value { 22 } else { 23 },
                            ))
                            .await;
                    }
                }
                "doDaylightCycle" => {
                    world.level_time.lock().await.send_time(&world).await;
                }
                "doWeatherCycle" => {
                    world.weather.lock().await.weather_cycle_enabled = value;
                }
                "doImmediateRespawn" => {
                    world
                        .broadcast_packet_all(&CGameEvent::new(
                            GameEvent::EnabledRespawnScreen,
                            if value { 1.0 } else { 0.0 },
                        ))
                        .await;
                }
                "doLimitedCrafting" => {
                    world
                        .broadcast_packet_all(&CGameEvent::new(
                            GameEvent::LimitedCrafting,
                            if value { 1.0 } else { 0.0 },
                        ))
                        .await;
                }
                _ => {}
            }
        }

        sender
            .send_message(TextComponent::translate(
                "commands.gamerule.set",
                [
                    TextComponent::text(self.0),
                    TextComponent::text(value.to_string()),
                ],
            ))
            .await;
        Ok(())
    }
}

struct SetIntRuleExecutor(&'static str);

#[async_trait]
impl CommandExecutor for SetIntRuleExecutor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let Ok(value) = BoundedNumArgumentConsumer::<i32>::find_arg(args, ARG_VALUE)? else {
            return Err(CommandError::InvalidConsumption(Some(ARG_VALUE.into())));
        };
        let world = target_world(sender, server).await?;
        let stored = {
            let mut rules = world.gamerules.write().unwrap_or_else(|e| e.into_inner());
            if !rules.set_int(self.0, value) {
                return Err(CommandError::GeneralCommandIssue(format!(
                    "Unknown game rule '{}'",
                    self.0
                )));
            }
            rules.get(self.0).map(|v| v.to_string()).unwrap_or_default()
        };
        if self.0 == "spawnChunkRadius" {
            let worlds = server.worlds.read().await.clone();
            for level in worlds {
                level.refresh_spawn_chunks().await;
            }
        }
        sender
            .send_message(TextComponent::translate(
                "commands.gamerule.set",
                [TextComponent::text(self.0), TextComponent::text(stored)],
            ))
            .await;
        Ok(())
    }
}

fn int_value_consumer(rule: &str) -> BoundedNumArgumentConsumer<i32> {
    BoundedNumArgumentConsumer::new()
        .min(0)
        .max(crate::world::gamerules::max_value(rule))
        .name(ARG_VALUE)
}

pub fn init_command_tree() -> CommandTree {
    let mut tree = CommandTree::new(NAMES, DESCRIPTION);
    for &rule in BOOL_RULES {
        tree = tree.then(
            literal(rule)
                .execute(QueryRuleExecutor(rule))
                .then(argument(ARG_VALUE, BoolArgConsumer).execute(SetBoolRuleExecutor(rule))),
        );
    }
    for &rule in INT_RULES {
        tree =
            tree.then(literal(rule).execute(QueryRuleExecutor(rule)).then(
                argument(ARG_VALUE, int_value_consumer(rule)).execute(SetIntRuleExecutor(rule)),
            ));
    }
    tree
}
