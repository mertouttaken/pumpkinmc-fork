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

pub const BOOL_RULES: &[&str] = &[
    "announceAdvancements",
    "doDaylightCycle",
    "doFireTick",
    "doImmediateRespawn",
    "doLimitedCrafting",
    "doMobLoot",
    "doMobSpawning",
    "doTileDrops",
    "doWeatherCycle",
    "drowningDamage",
    "fallDamage",
    "fireDamage",
    "freezeDamage",
    "keepInventory",
    "mobExplosionDropDecay",
    "tntExplosionDropDecay",
    "mobGriefing",
    "naturalRegeneration",
    "pvp",
    "reducedDebugInfo",
    "sendCommandFeedback",
    "showDeathMessages",
];

pub const INT_RULES: &[&str] = &[
    "maxCommandChainLength",
    "maxEntityCramming",
    "playersSleepingPercentage",
    "randomTickSpeed",
    "spawnRadius",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct GameRules {
    pub announce_advancements: bool,
    pub do_daylight_cycle: bool,
    pub do_fire_tick: bool,
    pub do_immediate_respawn: bool,
    pub do_limited_crafting: bool,
    pub do_mob_loot: bool,
    pub do_mob_spawning: bool,
    pub do_tile_drops: bool,
    pub do_weather_cycle: bool,
    pub drowning_damage: bool,
    pub fall_damage: bool,
    pub fire_damage: bool,
    pub freeze_damage: bool,
    pub keep_inventory: bool,
    pub mob_explosion_drop_decay: bool,
    pub tnt_explosion_drop_decay: bool,
    pub mob_griefing: bool,
    pub natural_regeneration: bool,
    pub pvp: bool,
    pub reduced_debug_info: bool,
    pub send_command_feedback: bool,
    pub show_death_messages: bool,
    pub max_command_chain_length: i32,
    pub max_entity_cramming: i32,
    pub players_sleeping_percentage: i32,
    pub random_tick_speed: i32,
    pub spawn_radius: i32,
    #[serde(skip)]
    failed: bool,
}

impl Default for GameRules {
    fn default() -> Self {
        Self {
            announce_advancements: true,
            do_daylight_cycle: true,
            do_fire_tick: true,
            do_immediate_respawn: false,
            do_limited_crafting: false,
            do_mob_loot: true,
            do_mob_spawning: true,
            do_tile_drops: true,
            do_weather_cycle: true,
            drowning_damage: true,
            fall_damage: true,
            fire_damage: true,
            freeze_damage: true,
            keep_inventory: false,
            mob_explosion_drop_decay: true,
            tnt_explosion_drop_decay: false,
            mob_griefing: true,
            natural_regeneration: true,
            pvp: true,
            reduced_debug_info: false,
            send_command_feedback: true,
            show_death_messages: true,
            max_command_chain_length: 65_536,
            max_entity_cramming: 24,
            players_sleeping_percentage: 100,
            random_tick_speed: 3,
            spawn_radius: 10,
            failed: false,
        }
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

    #[must_use]
    pub fn get(&self, name: &str) -> Option<GameRuleValue> {
        match name {
            "announceAdvancements" => Some(GameRuleValue::Bool(self.announce_advancements)),
            "doDaylightCycle" => Some(GameRuleValue::Bool(self.do_daylight_cycle)),
            "doFireTick" => Some(GameRuleValue::Bool(self.do_fire_tick)),
            "doImmediateRespawn" => Some(GameRuleValue::Bool(self.do_immediate_respawn)),
            "doLimitedCrafting" => Some(GameRuleValue::Bool(self.do_limited_crafting)),
            "doMobLoot" => Some(GameRuleValue::Bool(self.do_mob_loot)),
            "doMobSpawning" => Some(GameRuleValue::Bool(self.do_mob_spawning)),
            "doTileDrops" => Some(GameRuleValue::Bool(self.do_tile_drops)),
            "doWeatherCycle" => Some(GameRuleValue::Bool(self.do_weather_cycle)),
            "drowningDamage" => Some(GameRuleValue::Bool(self.drowning_damage)),
            "fallDamage" => Some(GameRuleValue::Bool(self.fall_damage)),
            "fireDamage" => Some(GameRuleValue::Bool(self.fire_damage)),
            "freezeDamage" => Some(GameRuleValue::Bool(self.freeze_damage)),
            "keepInventory" => Some(GameRuleValue::Bool(self.keep_inventory)),
            "mobExplosionDropDecay" => Some(GameRuleValue::Bool(self.mob_explosion_drop_decay)),
            "tntExplosionDropDecay" => Some(GameRuleValue::Bool(self.tnt_explosion_drop_decay)),
            "mobGriefing" => Some(GameRuleValue::Bool(self.mob_griefing)),
            "naturalRegeneration" => Some(GameRuleValue::Bool(self.natural_regeneration)),
            "pvp" => Some(GameRuleValue::Bool(self.pvp)),
            "reducedDebugInfo" => Some(GameRuleValue::Bool(self.reduced_debug_info)),
            "sendCommandFeedback" => Some(GameRuleValue::Bool(self.send_command_feedback)),
            "showDeathMessages" => Some(GameRuleValue::Bool(self.show_death_messages)),
            "maxCommandChainLength" => Some(GameRuleValue::Int(self.max_command_chain_length)),
            "maxEntityCramming" => Some(GameRuleValue::Int(self.max_entity_cramming)),
            "playersSleepingPercentage" => {
                Some(GameRuleValue::Int(self.players_sleeping_percentage))
            }
            "randomTickSpeed" => Some(GameRuleValue::Int(self.random_tick_speed)),
            "spawnRadius" => Some(GameRuleValue::Int(self.spawn_radius)),
            _ => None,
        }
    }

    pub fn set_bool(&mut self, name: &str, value: bool) -> bool {
        match name {
            "announceAdvancements" => self.announce_advancements = value,
            "doDaylightCycle" => self.do_daylight_cycle = value,
            "doFireTick" => self.do_fire_tick = value,
            "doImmediateRespawn" => self.do_immediate_respawn = value,
            "doLimitedCrafting" => self.do_limited_crafting = value,
            "doMobLoot" => self.do_mob_loot = value,
            "doMobSpawning" => self.do_mob_spawning = value,
            "doTileDrops" => self.do_tile_drops = value,
            "doWeatherCycle" => self.do_weather_cycle = value,
            "drowningDamage" => self.drowning_damage = value,
            "fallDamage" => self.fall_damage = value,
            "fireDamage" => self.fire_damage = value,
            "freezeDamage" => self.freeze_damage = value,
            "keepInventory" => self.keep_inventory = value,
            "mobExplosionDropDecay" => self.mob_explosion_drop_decay = value,
            "tntExplosionDropDecay" => self.tnt_explosion_drop_decay = value,
            "mobGriefing" => self.mob_griefing = value,
            "naturalRegeneration" => self.natural_regeneration = value,
            "pvp" => self.pvp = value,
            "reducedDebugInfo" => self.reduced_debug_info = value,
            "sendCommandFeedback" => self.send_command_feedback = value,
            "showDeathMessages" => self.show_death_messages = value,
            _ => return false,
        }
        true
    }

    pub fn set_int(&mut self, name: &str, value: i32) -> bool {
        match name {
            "maxCommandChainLength" => self.max_command_chain_length = value.clamp(0, 1_000_000),
            "maxEntityCramming" => self.max_entity_cramming = value.clamp(0, 1_000),
            "playersSleepingPercentage" => self.players_sleeping_percentage = value.clamp(0, 1_000),
            "randomTickSpeed" => self.random_tick_speed = value.clamp(0, 4_096),
            "spawnRadius" => self.spawn_radius = value.clamp(0, 1_000),
            _ => return false,
        }
        true
    }
}
