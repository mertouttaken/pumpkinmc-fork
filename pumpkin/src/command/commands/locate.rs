use crate::command::{
    CommandError, CommandExecutor, CommandSender,
    args::{Arg, ConsumedArgs, simple::SimpleArgConsumer},
    tree::{
        CommandTree,
        builder::{argument, literal},
    },
};
use async_trait::async_trait;
use pumpkin_util::{math::vector2::Vector2, text::TextComponent};
const NAME: &str = "name";
struct Executor;
#[async_trait]
impl CommandExecutor for Executor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &crate::server::Server,
        args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let Some(Arg::Simple(target)) = args.get(&NAME) else {
            return Err(CommandError::InvalidConsumption(Some(NAME.into())));
        };
        let name = target.trim_start_matches("minecraft:").to_ascii_lowercase();
        let (level, origin) = match sender {
            CommandSender::Player(p) => {
                let pos = p.position();
                (
                    p.living_entity.entity.world.read().await.level.clone(),
                    Vector2::new(pos.x.floor() as i32, pos.z.floor() as i32),
                )
            }
            _ => {
                let worlds = server.worlds.read().await;
                let Some(w) = worlds.first() else {
                    return Err(CommandError::GeneralCommandIssue("No world loaded".into()));
                };
                (w.level.clone(), Vector2::new(0, 0))
            }
        };
        static SEARCH: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let Ok(permit) = SEARCH.try_acquire() else {
            sender
                .send_message(TextComponent::text("Bir yapı araması zaten sürüyor."))
                .await;
            return Ok(());
        };
        let query = name.clone();
        let hit = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            level.locate(&query, origin)
        })
        .await
        .map_err(|_| CommandError::GeneralCommandIssue("Structure search failed".into()))?;
        let message = match hit {
            Some([x, y, z]) => format!("{name} için planlanan konum  {x} {y} {z}"),
            None => format!("{name} için etkin bir yapı planı arama alanında bulunamadı."),
        };
        sender.send_message(TextComponent::text(message)).await;
        Ok(())
    }
}
pub fn init_command_tree() -> CommandTree {
    CommandTree::new(["locate"], "Find a planned Terraform structure")
        .then(literal("structure").then(argument(NAME, SimpleArgConsumer).execute(Executor)))
        .then(argument(NAME, SimpleArgConsumer).execute(Executor))
}
