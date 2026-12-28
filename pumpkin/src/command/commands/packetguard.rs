use crate::{
    command::{
        CommandError, CommandExecutor, CommandSender,
        args::ConsumedArgs,
        tree::{CommandTree, builder::literal},
    },
    net::packetguard,
    server::Server,
};
use async_trait::async_trait;
use pumpkin_util::text::TextComponent;
enum Action {
    Status,
    Reload,
    Reset,
}
#[async_trait]
impl CommandExecutor for Action {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        _: &Server,
        _: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let message = match self {
            Self::Status => packetguard::status(),
            Self::Reset => {
                packetguard::reset();
                "PacketGuard sayaçları sıfırlandı.".into()
            }
            Self::Reload => {
                tokio::task::spawn_blocking(packetguard::reload)
                    .await
                    .map_err(|e| CommandError::GeneralCommandIssue(e.to_string()))?
                    .map_err(CommandError::GeneralCommandIssue)?;
                format!("Ayarlar yenilendi. {}", packetguard::status())
            }
        };
        sender.send_message(TextComponent::text(message)).await;
        Ok(())
    }
}
pub fn tree() -> CommandTree {
    CommandTree::new(["packetguard"], "Inspect or reload packet limits.")
        .execute(Action::Status)
        .then(literal("status").execute(Action::Status))
        .then(literal("reload").execute(Action::Reload))
        .then(literal("reset").execute(Action::Reset))
}
