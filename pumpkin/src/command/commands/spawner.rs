use crate::command::{
    CommandError, CommandExecutor, CommandSender,
    args::{
        ConsumedArgs, FindArg, FindArgDefaultName, bounded_num::BoundedNumArgumentConsumer,
        players::PlayersArgumentConsumer, simple::SimpleArgConsumer,
    },
    tree::{
        CommandTree,
        builder::{argument, argument_default_name, literal},
    },
};
use async_trait::async_trait;
use pumpkin_data::item::Item;
use pumpkin_inventory::player::{SLOT_HOTBAR_END, SLOT_INV_START};
use pumpkin_util::text::TextComponent;
use pumpkin_world::item::ItemStack;

struct Give;
fn amount() -> BoundedNumArgumentConsumer<i32> {
    BoundedNumArgumentConsumer::new()
        .name("adet")
        .min(1)
        .max(2304)
}
#[async_trait]
impl CommandExecutor for Give {
    async fn execute<'a>(
        &self,
        sender: &mut CommandSender,
        _server: &crate::server::Server,
        args: &ConsumedArgs<'a>,
    ) -> Result<(), CommandError> {
        let [player] = PlayersArgumentConsumer.find_arg_default_name(args)? else {
            return Err(CommandError::GeneralCommandIssue(
                "Tek bir çevrimiçi oyuncu seç.".into(),
            ));
        };
        let name = SimpleArgConsumer::find_arg(args, "spawner_adi")?.to_ascii_lowercase();
        let name = name.strip_prefix("minecraft:").unwrap_or(&name);
        let kind = crate::block::spawner::mob_kind(name)
            .ok_or_else(|| CommandError::GeneralCommandIssue("Geçersiz mob türü.".into()))?;
        let count = amount().find_arg_default_name(args)?.map_err(|_| {
            CommandError::GeneralCommandIssue("Adet 1 ile 2304 arasında olmalı.".into())
        })? as usize;
        let mut stack = ItemStack::new(1, Item::SPAWNER);
        let title = format!("{} Spawner", kind.resource_name);
        let mut tag = vec![8];
        tag.extend((title.len() as u16).to_be_bytes());
        tag.extend(title.as_bytes());
        stack.patch.added.push((6, tag));
        let max = stack.item.components.max_stack_size;
        let mut left = count;
        let mut inv = player.inventory.lock().await;
        let mut updates = vec![];
        for slot in SLOT_INV_START..=SLOT_HOTBAR_END {
            let Ok(cell) = inv.get_slot(slot) else {
                continue;
            };
            let current = match cell {
                Some(s) if *s == stack => s.item_count,
                None => 0,
                _ => continue,
            };
            let add = left.min(usize::from(max.saturating_sub(current)));
            if add == 0 {
                continue;
            }
            stack.item_count = current + add as u8;
            updates.push((slot, stack.clone()));
            left -= add;
            if left == 0 {
                break;
            }
        }
        if left != 0 {
            return Err(CommandError::GeneralCommandIssue(
                "Oyuncunun envanterinde yeterli yer yok.".into(),
            ));
        }
        for (slot, s) in updates {
            player.update_single_slot(&mut inv, slot, s).await;
        }
        drop(inv);
        sender
            .send_message(TextComponent::text(format!(
                "{} adlı oyuncuya {count} adet {title} verildi.",
                player.gameprofile.name
            )))
            .await;
        Ok(())
    }
}
pub fn init_command_tree() -> CommandTree {
    CommandTree::new(["spawner"], "Give a mob spawner to a player.").then(
        literal("give").then(
            argument_default_name(PlayersArgumentConsumer).then(
                argument("spawner_adi", SimpleArgConsumer)
                    .then(argument_default_name(amount()).execute(Give)),
            ),
        ),
    )
}
