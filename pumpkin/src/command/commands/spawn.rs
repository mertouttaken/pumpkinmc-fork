use crate::command::tree::RawArgs;
use crate::{
    command::{
        CommandError, CommandExecutor, CommandSender,
        args::{
            Arg, ArgumentConsumer, ConsumedArgs, FindArg, GetClientSideArgParser,
            players::PlayersArgumentConsumer, position_block::BlockPosArgumentConsumer,
        },
        tree::{CommandTree, builder::argument},
    },
    server::Server,
};
use CommandError::GeneralCommandIssue as Issue;
use async_trait::async_trait;
use pumpkin_protocol::client::play::{
    ArgumentType, CSpawnPosition, CommandSuggestion, SuggestionProviders,
};

struct SpawnAngle;
impl GetClientSideArgParser for SpawnAngle {
    fn get_client_side_parser(&self) -> ArgumentType<'_> {
        ArgumentType::Angle
    }
    fn get_client_side_suggestion_type_override(&self) -> Option<SuggestionProviders> {
        None
    }
}
#[async_trait]
impl ArgumentConsumer for SpawnAngle {
    async fn consume<'a>(
        &'a self,
        _: &CommandSender,
        _: &'a Server,
        args: &mut RawArgs<'a>,
    ) -> Option<Arg<'a>> {
        Some(Arg::Simple(args.pop()?))
    }
    async fn suggest<'a>(
        &'a self,
        _: &CommandSender,
        _: &'a Server,
        _: &'a str,
    ) -> Result<Option<Vec<CommandSuggestion>>, CommandError> {
        Ok(None)
    }
}
use pumpkin_util::{math::position::BlockPos, text::TextComponent};

#[derive(Clone, Copy)]
enum Spawn {
    Personal,
    Global,
}

fn angle(sender: &CommandSender, raw: &str) -> Result<f32, CommandError> {
    let (base, value) = if let Some(offset) = raw.strip_prefix('~') {
        let p = sender
            .as_player()
            .ok_or_else(|| Issue("Relative angles require a player".into()))?;
        (
            p.living_entity.entity.yaw.load(),
            if offset.is_empty() { "0" } else { offset },
        )
    } else {
        (0., raw)
    };
    let yaw = base
        + value
            .parse::<f32>()
            .map_err(|_| Issue("Invalid spawn angle".into()))?;
    if !yaw.is_finite() {
        return Err(Issue("Invalid spawn angle".into()));
    }
    Ok((yaw + 180.).rem_euclid(360.) - 180.)
}

#[async_trait]
impl CommandExecutor for Spawn {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let pos = match args.get("pos") {
            Some(Arg::BlockPos(pos)) => *pos,
            _ => {
                let v = sender
                    .position()
                    .ok_or_else(|| Issue("Specify spawn coordinates from console".into()))?;
                BlockPos::floored(v.x, v.y, v.z)
            }
        };
        if !(-30000000..30000000).contains(&pos.0.x)
            || !(-30000000..30000000).contains(&pos.0.z)
            || !(-64..319).contains(&pos.0.y)
        {
            return Err(Issue("Spawn position outside world bounds".into()));
        }
        let yaw = match args.get("angle") {
            Some(Arg::Simple(s)) => angle(sender, s)?,
            _ => 0.,
        };
        let subject = match self {
            Self::Global => {
                let world = server
                    .worlds
                    .read()
                    .await
                    .first()
                    .cloned()
                    .ok_or_else(|| Issue("World unavailable".into()))?;
                world.custom_spawn.store(Some((pos, yaw)));
                world.refresh_spawn_chunks().await;
                world
                    .broadcast_packet_all(&CSpawnPosition {
                        location: pos,
                        angle: yaw,
                    })
                    .await;
                "World".to_owned()
            }
            Self::Personal => {
                let targets = if args.contains_key("targets") {
                    PlayersArgumentConsumer::find_arg(args, "targets")?.to_vec()
                } else {
                    sender.as_player().into_iter().collect()
                };
                if targets.is_empty() {
                    return Err(Issue("No player selected".into()));
                }
                for player in &targets {
                    player
                        .anchor_spawn
                        .store(false, std::sync::atomic::Ordering::Relaxed);
                    player.respawn.store(Some((pos, Some(yaw))));
                }
                format!("{} player(s)", targets.len())
            }
        };
        sender
            .send_message(TextComponent::text(format!(
                "{subject} spawn set to {} {} {} (yaw {yaw})",
                pos.0.x, pos.0.y, pos.0.z
            )))
            .await;
        Ok(())
    }
}
pub fn personal() -> CommandTree {
    CommandTree::new(["spawnpoint"], "Set a personal respawn point.")
        .execute(Spawn::Personal)
        .then(
            argument("targets", PlayersArgumentConsumer)
                .execute(Spawn::Personal)
                .then(
                    argument("pos", BlockPosArgumentConsumer)
                        .execute(Spawn::Personal)
                        .then(argument("angle", SpawnAngle).execute(Spawn::Personal)),
                ),
        )
}
pub fn global() -> CommandTree {
    CommandTree::new(["setworldspawn"], "Set the world spawn point.")
        .execute(Spawn::Global)
        .then(
            argument("pos", BlockPosArgumentConsumer)
                .execute(Spawn::Global)
                .then(argument("angle", SpawnAngle).execute(Spawn::Global)),
        )
}
