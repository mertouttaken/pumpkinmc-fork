use pumpkin_util::PermissionLvl;

use super::dispatcher::CommandDispatcher;

mod ban;
mod banip;
mod banlist;
mod bossbar;
mod clear;
mod damage;
pub mod defaultgamemode;
mod deop;
mod difficulty;
mod effect;
mod enchant;
mod experience;
mod fill;
mod gamemode;
mod gamerule;
mod give;
mod help;
mod kick;
mod kill;
mod list;
mod locate;
mod op;
mod packetguard;
mod pardon;
mod pardonip;
mod particle;
mod playsound;
mod plugin;
mod plugins;
mod say;
mod scoreboard;
mod seed;
mod setblock;
mod spawn;
mod spawner;
mod stop;
mod stopsound;
mod summon;
mod team;
mod teleport;
mod tick;
mod time;
mod timings;
mod title;
mod tps;
mod weather;
mod whitelist;

#[must_use]
pub fn default_dispatcher() -> CommandDispatcher {
    let mut dispatcher = CommandDispatcher::default();

    // Zero
    dispatcher.register(help::init_command_tree(), PermissionLvl::Zero);
    dispatcher.register(list::init_command_tree(), PermissionLvl::Zero);
    dispatcher.register(tps::init_command_tree(), PermissionLvl::Zero);
    // Two
    dispatcher.register(spawn::personal(), PermissionLvl::Two);
    dispatcher.register(spawn::global(), PermissionLvl::Two);
    dispatcher.register(enchant::tree(), PermissionLvl::Two);
    dispatcher.register(kill::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(effect::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(teleport::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(time::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(spawner::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(give::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(clear::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(setblock::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(locate::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(seed::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(fill::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(playsound::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(title::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(summon::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(experience::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(weather::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(particle::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(damage::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(bossbar::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(say::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(gamemode::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(stopsound::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(defaultgamemode::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(scoreboard::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(team::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(difficulty::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(gamerule::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(timings::init_command_tree(), PermissionLvl::Two);
    dispatcher.register(tick::tree(), PermissionLvl::Three);
    // Three
    dispatcher.register(whitelist::tree(), PermissionLvl::Three);
    dispatcher.register(packetguard::tree(), PermissionLvl::Three);
    dispatcher.register_console_only(op::init_command_tree(), PermissionLvl::Three);
    dispatcher.register_console_only(deop::init_command_tree(), PermissionLvl::Three);
    dispatcher.register(kick::init_command_tree(), PermissionLvl::Three);
    dispatcher.register_console_only(plugin::init_command_tree(), PermissionLvl::Three);
    dispatcher.register(plugins::init_command_tree(), PermissionLvl::Three);
    dispatcher.register(ban::init_command_tree(), PermissionLvl::Three);
    dispatcher.register_console_only(banip::init_command_tree(), PermissionLvl::Three);
    dispatcher.register_console_only(banlist::init_command_tree(), PermissionLvl::Three);
    dispatcher.register(pardon::init_command_tree(), PermissionLvl::Three);
    dispatcher.register_console_only(pardonip::init_command_tree(), PermissionLvl::Three);
    // Four
    dispatcher.register(stop::init_command_tree(), PermissionLvl::Four);

    dispatcher
}
