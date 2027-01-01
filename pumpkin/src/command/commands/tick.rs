use crate::command::{
    CommandError, CommandExecutor, CommandSender,
    args::{Arg, ConsumedArgs, simple::SimpleArgConsumer},
    tree::{
        CommandTree,
        builder::{argument, literal},
    },
};
use async_trait::async_trait;
use pumpkin_util::text::TextComponent;
const VALUE: &str = "duration";
struct Executor(&'static str);
fn duration(raw: &str) -> Option<i32> {
    let (text, multiplier) = if let Some(n) = raw.strip_suffix('s') {
        (n, 20.)
    } else if let Some(n) = raw.strip_suffix('d') {
        (n, 24000.)
    } else {
        (raw.strip_suffix('t').unwrap_or(raw), 1.)
    };
    let value = (text.parse::<f64>().ok()? * multiplier).round();
    (1.0..=i32::MAX as f64)
        .contains(&value)
        .then_some(value as i32)
}
#[async_trait]
impl CommandExecutor for Executor {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        server: &crate::server::Server,
        args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let raw = match args.get(&VALUE) {
            Some(Arg::Simple(s)) => s.to_string(),
            _ => "1".into(),
        };
        let error = || CommandError::GeneralCommandIssue("Invalid tick argument".into());
        match self.0 {
            "freeze" | "unfreeze" => {
                server
                    .tick_control
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .sprint_ticks = 0;
                server.set_tick_frozen(self.0 == "freeze").await;
            }
            "rate" => {
                let rate = raw
                    .parse::<f32>()
                    .ok()
                    .filter(|r| (1.0..=10000.).contains(r))
                    .ok_or_else(error)?;
                server.set_tick_rate(rate).await;
            }
            "step" => {
                if !server
                    .tick_control
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .frozen
                {
                    return Err(CommandError::GeneralCommandIssue(
                        "Freeze the game before stepping".into(),
                    ));
                }
                let count = if raw == "stop" {
                    0
                } else {
                    duration(&raw).ok_or_else(error)?
                };
                server.step_ticks(count).await;
            }
            "sprint" => {
                let count = if raw == "stop" {
                    0
                } else {
                    duration(&raw).ok_or_else(error)?
                };
                let mut ctl = server
                    .tick_control
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                ctl.sprint_ticks = count;
                ctl.step_ticks = 0;
            }
            _ => {}
        }
        let status = {
            let ctl = server
                .tick_control
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            format!(
                "{} TPS | frozen={} | step={} | sprint={}",
                ctl.tick_rate, ctl.frozen, ctl.step_ticks, ctl.sprint_ticks
            )
        };
        sender.send_message(TextComponent::text(status)).await;
        Ok(())
    }
}
pub fn tree() -> CommandTree {
    CommandTree::new(["tick"], "Control the simulation clock")
        .then(literal("query").execute(Executor("query")))
        .then(literal("freeze").execute(Executor("freeze")))
        .then(literal("unfreeze").execute(Executor("unfreeze")))
        .then(
            literal("step")
                .execute(Executor("step"))
                .then(argument(VALUE, SimpleArgConsumer).execute(Executor("step"))),
        )
        .then(
            literal("sprint").then(argument(VALUE, SimpleArgConsumer).execute(Executor("sprint"))),
        )
        .then(literal("rate").then(argument(VALUE, SimpleArgConsumer).execute(Executor("rate"))))
}
