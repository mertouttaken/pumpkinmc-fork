use crate::{
    command::{
        CommandError, CommandExecutor, CommandSender,
        args::{Arg, ConsumedArgs, simple::SimpleArgConsumer},
        tree::{
            CommandTree,
            builder::{argument, literal},
        },
    },
    server::Server,
};
use CommandError::GeneralCommandIssue as Issue;
use async_trait::async_trait;
use pumpkin_config::whitelist::{Action, manage};
use pumpkin_util::text::TextComponent;

struct Executor(Action);
#[async_trait]
impl CommandExecutor for Executor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        _: &Server,
        args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let target = match args.get("player") {
            Some(Arg::Simple(name)) => Some(name.to_string()),
            _ => None,
        };
        let action = self.0;
        let message = tokio::task::spawn_blocking(move || manage(action, target))
            .await
            .map_err(|_| Issue("Whitelist task failed".into()))?
            .map_err(Issue)?;
        sender.send_message(TextComponent::text(message)).await;
        Ok(())
    }
}
pub fn tree() -> CommandTree {
    CommandTree::new(["whitelist"], "Manage login access by name or UUID.")
        .then(literal("on").execute(Executor(Action::On)))
        .then(literal("off").execute(Executor(Action::Off)))
        .then(literal("list").execute(Executor(Action::List)))
        .then(literal("reload").execute(Executor(Action::Reload)))
        .then(
            literal("add")
                .then(argument("player", SimpleArgConsumer).execute(Executor(Action::Add))),
        )
        .then(
            literal("remove")
                .then(argument("player", SimpleArgConsumer).execute(Executor(Action::Remove))),
        )
}
