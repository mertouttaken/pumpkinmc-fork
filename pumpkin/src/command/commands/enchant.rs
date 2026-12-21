use crate::{
    command::{
        CommandError, CommandExecutor, CommandSender,
        args::{
            ConsumedArgs, FindArg, FindArgDefaultName, bounded_num::BoundedNumArgumentConsumer,
            players::PlayersArgumentConsumer, resource_location::ResourceLocationArgumentConsumer,
        },
        tree::{CommandTree, builder::argument},
    },
    entity::enchanting::apply_command_enchantment,
    server::Server,
};
use CommandError::GeneralCommandIssue as Issue;
use async_trait::async_trait;
use pumpkin_protocol::client::play::EquipmentSlot;
use pumpkin_util::text::TextComponent;

struct Enchant;
fn level() -> BoundedNumArgumentConsumer<i32> {
    BoundedNumArgumentConsumer::new()
        .name("level")
        .min(1)
        .max(255)
}
#[async_trait]
impl CommandExecutor for Enchant {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        _: &Server,
        args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let targets = PlayersArgumentConsumer::find_arg(args, "targets")?;
        let raw = ResourceLocationArgumentConsumer::find_arg(args, "enchantment")?;
        let name = raw.strip_prefix("minecraft:").unwrap_or(raw);
        let lvl = if args.contains_key("level") {
            level()
                .find_arg_default_name(args)?
                .map_err(|_| Issue("Invalid enchantment level".into()))? as u8
        } else {
            1
        };
        let mut changed = 0;
        let mut reason = "No player selected";
        for player in targets {
            let item = {
                let mut inv = player.inventory().lock().await;
                let Some(item) = inv.held_item_mut() else {
                    reason = "No item in main hand";
                    continue;
                };
                if let Err(e) = apply_command_enchantment(item, name, lvl) {
                    reason = e;
                    continue;
                }
                item.clone()
            };
            player.send_inventory().await;
            player
                .living_entity
                .send_equipment_changes(&[(EquipmentSlot::MainHand, item)])
                .await;
            changed += 1;
        }
        if changed == 0 {
            return Err(Issue(reason.into()));
        }
        sender
            .send_message(TextComponent::text(format!(
                "Applied {name} {lvl} to {changed}/{} player(s)",
                targets.len()
            )))
            .await;
        Ok(())
    }
}
pub fn tree() -> CommandTree {
    CommandTree::new(
        ["enchant"],
        "Enchant the main-hand item of selected players.",
    )
    .then(
        argument("targets", PlayersArgumentConsumer).then(
            argument("enchantment", ResourceLocationArgumentConsumer::new(false))
                .execute(Enchant)
                .then(argument("level", level()).execute(Enchant)),
        ),
    )
}
