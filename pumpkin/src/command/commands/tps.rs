use std::time::Instant;

use async_trait::async_trait;
use pumpkin_config::BASIC_CONFIG;
use pumpkin_util::text::{TextComponent, color::NamedColor};

use crate::{
    command::{
        CommandError, CommandExecutor, CommandSender, args::ConsumedArgs, tree::CommandTree,
    },
    server::Server,
};

struct Executor;

#[async_trait]
impl CommandExecutor for Executor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &Server,
        _args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let report = server.tick_metrics.lock().unwrap().report(Instant::now());
        let rates = report
            .tps
            .map(|rate| rate.map_or("-".to_owned(), |tps| format!("{tps:.2}")));
        let target = BASIC_CONFIG.tps;

        sender
            .send_message(TextComponent::text("Sunucu performansı").color_named(NamedColor::Gold))
            .await;
        sender
            .send_message(TextComponent::text(format!(
                "TPS (1 / 5 / 15 dk) {} / {} / {}  |  Hedef {:.2}",
                rates[0], rates[1], rates[2], target
            )))
            .await;

        let mspt = report.mspt.map_or_else(
            || "MSPT (son 1 dk) Henüz tamamlanmış örnek yok".to_owned(),
            |(average, peak)| {
                format!(
                    "MSPT (son 1 dk) Ort. {average:.2} ms  |  En uzun {peak:.2} ms  |  {} tick",
                    report.recent_ticks
                )
            },
        );
        sender.send_message(TextComponent::text(mspt)).await;
        if target.is_finite() && target > 0.0 {
            sender
                .send_message(TextComponent::text(format!(
                    "Tick bütçesi {:.2} ms  |  Ölçüm {} sn",
                    1000.0 / target,
                    report.measured_seconds
                )))
                .await;
        }
        Ok(())
    }
}

pub fn init_command_tree() -> CommandTree {
    CommandTree::new(["tps"], "Show live tick rate and tick processing times.").execute(Executor)
}
