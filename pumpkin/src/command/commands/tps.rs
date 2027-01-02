use std::time::Instant;

use async_trait::async_trait;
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
            .short_tps
            .map(|rate| rate.map_or("-".to_owned(), |tps| format!("{tps:.2}")));
        let target = server.current_tick_rate();

        sender
            .send_message(TextComponent::text("Sunucu performansı").color_named(NamedColor::Gold))
            .await;
        sender
            .send_message(TextComponent::text(format!(
                "TPS (5 / 10 / 15 / 60 sn) {} / {} / {} / {}",
                rates[0], rates[1], rates[2], rates[3]
            )))
            .await;

        let mspt = report.mspt.map_or_else(
            || "MSPT (son 1 dk) Tamamlanmış tick yok".to_owned(),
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
                    "Hedef {target:.2}  |  Tick bütçesi {:.2} ms  |  Ölçüm {} sn",
                    1000.0 / target,
                    report.measured_seconds.min(60)
                )))
                .await;
        }
        Ok(())
    }
}

pub fn init_command_tree() -> CommandTree {
    CommandTree::new(["tps"], "Show live tick rate and tick processing times.").execute(Executor)
}
