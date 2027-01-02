use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};

const GAMERULES_FILE: &str = "pumpkin-gamerules-v1.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameRuleValue {
    Bool(bool),
    Int(i32),
}

impl std::fmt::Display for GameRuleValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bool(v) => write!(f, "{v}"),
            Self::Int(v) => write!(f, "{v}"),
        }
    }
}

// Keep the command tree, stored values and defaults in a single declaration.
// pvp is a fork extension retained for existing worlds.
macro_rules! define_rules {
    (bool { $($key:literal => $field:ident = $default:literal,)* }
     int { $($name:literal => $number:ident = $value:literal,)* }) => {
        pub const BOOL_RULES: &[&str] = &[$($key,)*];
        pub const INT_RULES: &[&str] = &[$($name,)*];

        #[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
        #[serde(default)]
        pub struct GameRules {
            $(pub $field: bool,)*
            $(pub $number: i32,)*
            #[serde(skip)]
            failed: bool,
        }

        impl Default for GameRules {
            fn default() -> Self {
                Self { $($field: $default,)* $($number: $value,)* failed: false }
            }
        }

        impl GameRules {
            pub fn get(&self, name: &str) -> Option<GameRuleValue> {
                match name {
                    $($key => Some(GameRuleValue::Bool(self.$field)),)*
                    $($name => Some(GameRuleValue::Int(self.$number)),)*
                    _ => None,
                }
            }

            pub fn set_bool(&mut self, name: &str, value: bool) -> bool {
                match name {
                    $($key => self.$field = value,)*
                    _ => return false,
                }
                true
            }

            pub fn set_int(&mut self, name: &str, value: i32) -> bool {
                if !(0..=max_value(name)).contains(&value) { return false; }
                match name {
                    $($name => self.$number = value,)*
                    _ => return false,
                }
                true
            }
        }
    };
}

pub(crate) fn max_value(name: &str) -> i32 {
    match name {
        "spawnChunkRadius" => 32,
        // Keep the fork's existing workload bounds.
        "maxCommandChainLength" => 1_000_000,
        "maxEntityCramming" | "playersSleepingPercentage" | "spawnRadius" => 1_000,
        "randomTickSpeed" => 4_096,
        _ => i32::MAX,
    }
}

define_rules! {
    bool {
        "announceAdvancements" => announce_advancements = true,
        "blockExplosionDropDecay" => block_explosion_drop_decay = true,
        "commandBlockOutput" => command_block_output = true,
        "disableElytraMovementCheck" => disable_elytra_movement_check = false,
        "disablePlayerMovementCheck" => disable_player_movement_check = false,
        "disableRaids" => disable_raids = false,
        "doDaylightCycle" => do_daylight_cycle = true,
        "doEntityDrops" => do_entity_drops = true,
        "doFireTick" => do_fire_tick = true,
        "doImmediateRespawn" => do_immediate_respawn = false,
        "doInsomnia" => do_insomnia = true,
        "doLimitedCrafting" => do_limited_crafting = false,
        "doMobLoot" => do_mob_loot = true,
        "doMobSpawning" => do_mob_spawning = true,
        "doPatrolSpawning" => do_patrol_spawning = true,
        "doTileDrops" => do_tile_drops = true,
        "doTraderSpawning" => do_trader_spawning = true,
        "doVinesSpread" => do_vines_spread = true,
        "doWardenSpawning" => do_warden_spawning = true,
        "doWeatherCycle" => do_weather_cycle = true,
        "drowningDamage" => drowning_damage = true,
        "enderPearlsVanishOnDeath" => ender_pearls_vanish_on_death = true,
        "fallDamage" => fall_damage = true,
        "fireDamage" => fire_damage = true,
        "forgiveDeadPlayers" => forgive_dead_players = true,
        "freezeDamage" => freeze_damage = true,
        "globalSoundEvents" => global_sound_events = true,
        "keepInventory" => keep_inventory = false,
        "lavaSourceConversion" => lava_source_conversion = false,
        "logAdminCommands" => log_admin_commands = true,
        "mobExplosionDropDecay" => mob_explosion_drop_decay = true,
        "mobGriefing" => mob_griefing = true,
        "naturalRegeneration" => natural_regeneration = true,
        "projectilesCanBreakBlocks" => projectiles_can_break_blocks = true,
        "reducedDebugInfo" => reduced_debug_info = false,
        "sendCommandFeedback" => send_command_feedback = true,
        "showDeathMessages" => show_death_messages = true,
        "spectatorsGenerateChunks" => spectators_generate_chunks = true,
        "tntExplosionDropDecay" => tnt_explosion_drop_decay = false,
        "universalAnger" => universal_anger = false,
        "waterSourceConversion" => water_source_conversion = true,
        "pvp" => pvp = true,
    }
    int {
        "commandModificationBlockLimit" => command_modification_block_limit = 32768,
        "maxCommandChainLength" => max_command_chain_length = 65536,
        "maxCommandForkCount" => max_command_fork_count = 65536,
        "maxEntityCramming" => max_entity_cramming = 24,
        "playersNetherPortalCreativeDelay" => players_nether_portal_creative_delay = 0,
        "playersNetherPortalDefaultDelay" => players_nether_portal_default_delay = 80,
        "playersSleepingPercentage" => players_sleeping_percentage = 100,
        "randomTickSpeed" => random_tick_speed = 3,
        "snowAccumulationHeight" => snow_accumulation_height = 1,
        "spawnChunkRadius" => spawn_chunk_radius = 2,
        "spawnRadius" => spawn_radius = 10,
    }
}

impl GameRules {
    #[must_use]
    pub fn failed() -> Self {
        Self {
            failed: true,
            ..Self::default()
        }
    }

    pub fn load(world_path: &Path) -> io::Result<Self> {
        let path = world_path.join(GAMERULES_FILE);
        let data = match fs::read(&path) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            res => res?,
        };
        serde_json::from_slice(&data).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
    }

    pub fn save(&self, world_path: &Path) -> io::Result<()> {
        if self.failed {
            return Err(io::Error::other(
                "Refusing to overwrite unreadable gamerules state",
            ));
        }
        let path = world_path.join(GAMERULES_FILE);
        if *self == Self::default() {
            if path.exists() {
                fs::remove_file(path)?;
            }
            return Ok(());
        }
        fs::create_dir_all(world_path)?;
        let bytes = serde_json::to_vec(self)?;
        pumpkin_world::data::write_bytes_atomic(&path, &bytes)
    }
}
