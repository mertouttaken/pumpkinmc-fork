use chunk::ChunkConfig;
use log::warn;
use logging::LoggingConfig;
use pumpkin_util::{Difficulty, GameMode, PermissionLvl};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use std::path::PathBuf;
use std::{
    env, fs,
    net::{Ipv4Addr, SocketAddr},
    num::NonZeroU8,
    path::Path,
    sync::LazyLock,
};
pub mod logging;
pub mod networking;

pub mod resource_pack;

pub use commands::CommandsConfig;
pub use networking::auth::AuthenticationConfig;
pub use networking::compression::CompressionConfig;
pub use networking::lan_broadcast::LANBroadcastConfig;
pub use networking::rcon::RCONConfig;
pub use pvp::PVPConfig;
pub use server_links::ServerLinksConfig;

mod commands;

pub mod chunk;
pub mod op;
mod player_data;
mod pvp;
mod server_links;

use networking::NetworkingConfig;
use player_data::PlayerDataConfig;
use resource_pack::ResourcePackConfig;

const CONFIG_ROOT_FOLDER: &str = "config/";

pub static BASIC_CONFIG: LazyLock<BasicConfiguration> = LazyLock::new(|| {
    let exec_dir = env::current_dir().unwrap();
    BasicConfiguration::load(&exec_dir)
});

#[cfg(not(feature = "test_helper"))]
static ADVANCED_CONFIG: LazyLock<AdvancedConfiguration> = LazyLock::new(|| {
    let exec_dir = env::current_dir().unwrap();
    AdvancedConfiguration::load(&exec_dir)
});

#[cfg(not(feature = "test_helper"))]
pub fn advanced_config() -> &'static AdvancedConfiguration {
    &ADVANCED_CONFIG
}

// This is pretty jank but it works :(
// TODO: Can we refactor this better?
#[cfg(feature = "test_helper")]
use std::cell::RefCell;

// Yes, we are leaking memory here, but it is only for tests. Need to maintain pairity with the
// non-test code
#[cfg(feature = "test_helper")]
thread_local! {
    // Needs to be thread local so we don't override the config while another test is running
    static ADVANCED_CONFIG: RefCell<&'static AdvancedConfiguration> = RefCell::new(Box::leak(Box::new(AdvancedConfiguration::default())));
}

#[cfg(feature = "test_helper")]
pub fn override_config_for_testing(config: AdvancedConfiguration) {
    ADVANCED_CONFIG.with_borrow_mut(|ref_config| {
        *ref_config = Box::leak(Box::new(config));
    });
}

#[cfg(feature = "test_helper")]
pub fn advanced_config() -> &'static AdvancedConfiguration {
    ADVANCED_CONFIG.with_borrow(|config| *config)
}

/// The idea is that Pumpkin should very customizable.
/// You can enable or disable features depending on your needs.
///
/// This also allows you get some performance or resource boosts.
/// Important: The configuration should match vanilla by default.
#[derive(Deserialize, Serialize, Default)]
#[serde(default)]
pub struct AdvancedConfiguration {
    /// Enable the 1.21.4 experimental minecart interpolation protocol.
    pub minecart_improvements: bool,
    pub minecarts: MinecartConfig,
    pub spawn_limits: SpawnLimits,
    pub spawner: SpawnerSettings,
    pub chunk_mob_limits: ChunkMobLimits,
    pub entity_tracking_range: EntityTrackingRange,
    pub performance: Performance,
    pub merge_radius: MergeRadius,
    pub entity_activation_range: EntityActivationRange,
    pub wake_up_inactive: WakeUpInactive,
    pub chunk_gc: ChunkGc,
    pub ticks_per: TicksPer,
    pub messages: Messages,
    pub whitelist: Whitelist,
    pub hopper: HopperConfig,
    pub auto_piston: AutoPistonConfig,
    pub mob_ai: MobAiConfig,
    pub redstone: RedstoneConfig,
    pub world_physics: WorldPhysicsConfig,
    pub survival: SurvivalConfig,
    pub gameplay: GameplayConfig,
    pub blocks: BlocksConfig,
    pub entities: EntitiesConfig,
    pub combat: CombatConfig,
    pub limits: LimitsConfig,
    pub logging: LoggingConfig,
    pub resource_pack: ResourcePackConfig,
    pub chunk: ChunkConfig,
    pub networking: NetworkingConfig,
    pub commands: CommandsConfig,
    pub pvp: PVPConfig,
    pub server_links: ServerLinksConfig,
    pub player_data: PlayerDataConfig,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct BasicConfiguration {
    /// The address to bind the server to.
    pub server_address: SocketAddr,
    /// The seed for world generation.
    pub seed: String,
    /// Enable Terraform-inspired terrain and structures for newly generated Overworld chunks.
    pub terraform_generation: bool,
    /// Use the stock density surface with the structure and decoration passes.
    /// Removes custom relief, camps and catacombs without rewriting existing settings.
    pub vanilla_terrain_profile: bool,
    #[serde(default)]
    pub enable_command_block: bool,
    /// Ordered directory packs under world/datapacks for supported generation overrides.
    pub generation_packs: Vec<String>,
    /// Individual Terraform passes or structures to skip in newly generated chunks.
    #[serde(default)]
    pub terraform_disabled_features: Vec<String>,
    /// Optional non-Vanilla underground catacombs.
    #[serde(default)]
    pub terraform_catacombs: bool,
    /// The maximum number of players allowed on the server. Specifying `0` disables the limit.
    pub max_players: u32,
    /// The maximum view distance for players.
    pub view_distance: NonZeroU8,
    /// The maximum simulated view distance.
    pub simulation_distance: NonZeroU8,
    /// The default game difficulty.
    pub default_difficulty: Difficulty,
    /// The op level assigned by the /op command
    pub op_permission_level: PermissionLvl,
    /// Whether the Nether dimension is enabled.
    pub allow_nether: bool,
    /// Whether the server is in hardcore mode.
    pub hardcore: bool,
    /// Whether online mode is enabled. Requires valid Minecraft accounts.
    pub online_mode: bool,
    /// Whether packet encryption is enabled. Required when online mode is enabled.
    pub encryption: bool,
    /// Message of the Day; the server's description displayed on the status screen.
    pub motd: String,
    /// The server's ticks per second.
    pub tps: f32,
    /// The default gamemode for players.
    pub default_gamemode: GameMode,
    /// If the server force the gamemode on join
    pub force_gamemode: bool,
    /// Whether to remove IPs from logs or not
    pub scrub_ips: bool,
    /// Whether to use a server favicon
    pub use_favicon: bool,
    /// Path to server favicon
    pub favicon_path: String,
    /// The default level name
    pub default_level_name: String,
}

impl Default for BasicConfiguration {
    fn default() -> Self {
        Self {
            server_address: SocketAddr::new(Ipv4Addr::new(0, 0, 0, 0).into(), 25565),
            seed: "".to_string(),
            terraform_generation: false,
            vanilla_terrain_profile: false,
            enable_command_block: false,
            generation_packs: Vec::new(),
            terraform_disabled_features: Vec::new(),
            terraform_catacombs: false,
            max_players: 100000,
            view_distance: NonZeroU8::new(10).unwrap(),
            simulation_distance: NonZeroU8::new(10).unwrap(),
            default_difficulty: Difficulty::Normal,
            op_permission_level: PermissionLvl::Four,
            allow_nether: true,
            hardcore: false,
            online_mode: true,
            encryption: true,
            motd: "A blazingly fast Pumpkin server!".to_string(),
            tps: 20.0,
            default_gamemode: GameMode::Survival,
            force_gamemode: false,
            scrub_ips: true,
            use_favicon: true,
            favicon_path: "icon.png".to_string(),
            default_level_name: "world".to_string(),
        }
    }
}

impl BasicConfiguration {
    pub fn get_world_path(&self) -> PathBuf {
        format!("./{}", self.default_level_name).parse().unwrap()
    }
}

trait LoadConfiguration {
    fn load(exec_dir: &Path) -> Self
    where
        Self: Sized + Default + Serialize + DeserializeOwned,
    {
        let config_dir = exec_dir.join(CONFIG_ROOT_FOLDER);
        if !config_dir.exists() {
            log::debug!("creating new config root folder");
            fs::create_dir(&config_dir).expect("Failed to create config root folder");
        }
        let path = config_dir.join(Self::get_path());

        let config = if path.exists() {
            let file_content = fs::read_to_string(&path)
                .unwrap_or_else(|_| panic!("Couldn't read configuration file at {:?}", &path));

            toml::from_str(&file_content).unwrap_or_else(|err| {
                panic!(
                    "Couldn't parse config at {:?}. Reason: {}. This is probably caused by a config update; just delete the old config and start Pumpkin again",
                    &path,
                    err.message()
                )
            })
        } else {
            let content = Self::default();

            if let Err(err) = fs::write(&path, toml::to_string(&content).unwrap()) {
                warn!(
                    "Couldn't write default config to {:?}. Reason: {}. This is probably caused by a config update; just delete the old config and start Pumpkin again",
                    &path, err
                );
            }

            content
        };

        config.validate();
        config
    }

    fn get_path() -> &'static Path;

    fn validate(&self);
}

impl LoadConfiguration for AdvancedConfiguration {
    fn get_path() -> &'static Path {
        Path::new("features.toml")
    }

    fn validate(&self) {
        let s = &self.spawner;
        assert!(
            s.min_spawn_delay >= 0
                && s.max_spawn_delay >= s.min_spawn_delay
                && (0..=128).contains(&s.required_player_range)
                && (0..=32).contains(&s.spawn_range)
                && (0..=128).contains(&s.spawn_count)
                && s.max_nearby_entities >= 0,
            "Invalid spawner configuration"
        );
        let t = &self.entity_tracking_range;
        assert!(
            (1..=1200).contains(&t.update_interval_ticks)
                && (0..=64).contains(&t.hysteresis)
                && [
                    t.animals, t.monsters, t.items, t.vehicles, t.displays, t.other
                ]
                .iter()
                .all(|v| (1..=512).contains(v))
        );
        let p = &self.performance;
        assert!(
            p.max_unacked_chunk_batches > 0
                && p.trident_despawn_rate > 0
                && p.mob_spawner_tick_rate <= 1000
                && p.piston_push_limit <= 64
                && p.breeding_delay_ticks >= 0
        );
        assert!(
            p.chunk_tasks_per_tick > 0
                && p.mob_spawn_range <= 32
                && p.item_despawn_rate > 0
                && p.arrow_despawn_rate > 0
        );
        assert!(
            [self.merge_radius.item, self.merge_radius.exp]
                .iter()
                .all(|r| (0.0..=32.0).contains(r))
        );
        assert!(
            (1..=1200).contains(&self.auto_piston.delay_ticks),
            "Invalid auto_piston delay_ticks (must be 1..=1200)"
        );
        let ai = &self.mob_ai;
        assert!(
            (16..=512).contains(&ai.astar_max_expansions)
                && (4..=100).contains(&ai.astar_repath_interval_ticks)
                && (1..=5).contains(&ai.blaze_volley_count)
                && (1..=64).contains(&ai.villager_trade_limit),
            "Invalid mob_ai configuration"
        );
        assert!(
            (1..=40).contains(&self.redstone.dispenser_trigger_delay_ticks),
            "Invalid redstone dispenser_trigger_delay_ticks (must be 1..=40)"
        );
        assert!(
            (20..=600).contains(&self.world_physics.beacon_pulse_interval_ticks),
            "Invalid world_physics beacon_pulse_interval_ticks (must be 20..=600)"
        );
        assert!(
            self.hopper.items_per_second.is_finite()
                && (0.0..=1280.0).contains(&self.hopper.items_per_second),
            "hopper.items_per_second must be between 0 and 1280"
        );
        let g = &self.gameplay;
        assert!(
            (0..=32767).contains(&g.anvil_max_level_cap)
                && g.anvil_break_chance.is_finite()
                && (0.0..=1.0).contains(&g.anvil_break_chance)
                && g.furnace_cook_speed_multiplier.is_finite()
                && (0.1..=20.0).contains(&g.furnace_cook_speed_multiplier)
                && g.furnace_fuel_duration_multiplier.is_finite()
                && (0.1..=20.0).contains(&g.furnace_fuel_duration_multiplier)
                && g.xp_drop_multiplier.is_finite()
                && (0.0..=100.0).contains(&g.xp_drop_multiplier)
                && (1..=100).contains(&g.mending_xp_to_durability_ratio)
                && g.ender_pearl_damage.is_finite()
                && (0.0..=100.0).contains(&g.ender_pearl_damage)
                && g.chorus_fruit_teleport_radius.is_finite()
                && (1.0..=64.0).contains(&g.chorus_fruit_teleport_radius),
            "Invalid gameplay configuration"
        );
        let b = &self.blocks;
        assert!(
            (1..=1024).contains(&b.sponge_absorption_limit)
                && (1..=16).contains(&b.sponge_absorption_radius)
                && (20..=12000).contains(&b.campfire_cook_time_ticks)
                && (1..=16).contains(&b.beehive_max_occupants)
                && (1..=1200).contains(&b.tnt_fuse_ticks),
            "Invalid blocks configuration"
        );
        let e = &self.entities;
        assert!(
            e.mob_equipment_drop_chance.is_finite()
                && (0.0..=1.0).contains(&e.mob_equipment_drop_chance)
                && e.looting_max_level <= 10
                && (20..=72000).contains(&e.sniffer_dig_cooldown_ticks)
                && (20..=72000).contains(&e.allay_duplication_cooldown_ticks)
                && (20..=2400).contains(&e.fishing_min_wait_ticks)
                && e.fishing_max_wait_ticks >= e.fishing_min_wait_ticks
                && e.fishing_max_wait_ticks <= 6000,
            "Invalid entities configuration"
        );
        let c = &self.combat;
        assert!(
            (0..=100).contains(&c.hurt_invulnerability_ticks)
                && c.critical_hit_multiplier.is_finite()
                && (1.0..=5.0).contains(&c.critical_hit_multiplier)
                && c.shield_disable_ticks <= 600
                && c.explosion_knockback_multiplier.is_finite()
                && (0.0..=5.0).contains(&c.explosion_knockback_multiplier),
            "Invalid combat configuration"
        );
        let l = &self.limits;
        assert!(
            l.explosion_max_power.is_finite()
                && (0.5..=64.0).contains(&l.explosion_max_power)
                && (64..=65536).contains(&l.chunk_packet_cache_max_entries),
            "Invalid limits configuration"
        );
        self.resource_pack.validate()
    }
}

impl LoadConfiguration for BasicConfiguration {
    fn get_path() -> &'static Path {
        Path::new("configuration.toml")
    }

    fn validate(&self) {
        let min = unsafe { NonZeroU8::new_unchecked(2) };
        let max = unsafe { NonZeroU8::new_unchecked(32) };

        assert!(
            self.view_distance.ge(&min),
            "View distance must be at least 2"
        );
        assert!(
            self.view_distance.le(&max),
            "View distance must be less than 32"
        );
        if self.online_mode {
            assert!(
                self.encryption,
                "When online mode is enabled, encryption must be enabled"
            )
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(default)]
pub struct HopperConfig {
    pub enabled: bool,
    pub items_per_second: f64,
    pub pickup_interval_ticks: u16,
    pub disable_move_event: bool,
}
impl Default for HopperConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            items_per_second: 2.5,
            pickup_interval_ticks: 8,
            disable_move_event: false,
        }
    }
}
impl HopperConfig {
    /// Fractional rates accumulate across ticks. Missed transfers do not build up a backlog.
    pub fn budget(&self, tick: i64, tps: f32) -> usize {
        if !self.enabled || self.items_per_second <= 0. || tick <= 0 {
            return 0;
        }
        let rate = self.items_per_second / f64::from(tps.max(1.));
        ((tick as f64 * rate).floor() - ((tick - 1) as f64 * rate).floor()) as usize
    }
}

pub mod packetguard;
pub mod whitelist;

#[derive(Serialize, Deserialize, Default, Clone, PartialEq)]
#[serde(default)]
pub struct Whitelist {
    pub enabled: bool,
    pub players: Vec<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Messages {
    pub server_full: String,
    pub restart: String,
    pub unsupported_version: String,
    pub shutdown_message: String,
    pub unknown_command: String,
    pub whitelist: String,
    pub banned: String,
    pub ip_banned: String,
}
impl Default for Messages {
    fn default() -> Self {
        Self {
            server_full: "Sunucu dolu.".into(),
            restart: "Sunucu yeniden başlatılıyor.".into(),
            unsupported_version: "Desteklenmeyen sürüm. Gerekli sürüm: {version}".into(),
            shutdown_message: "Sunucu kapatıldı.".into(),
            unknown_command: "Bilinmeyen komut. /{command}".into(),
            whitelist: "Sunucu whitelist modunda. İzin listesinde değilsin.".into(),
            banned: "Sunucudan banlandın. Sebep: {reason}".into(),
            ip_banned: "Sunucudan IP banı aldın. Sebep: {reason}".into(),
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct EntityTrackingRange {
    pub enabled: bool,
    pub player_collisions: bool,
    pub animals: i32,
    pub monsters: i32,
    pub items: i32,
    pub vehicles: i32,
    pub displays: i32,
    pub other: i32,
    pub hysteresis: i32,
    pub update_interval_ticks: u32,
}
impl Default for EntityTrackingRange {
    fn default() -> Self {
        Self {
            enabled: true,
            player_collisions: false,
            animals: 48,
            monsters: 48,
            items: 32,
            vehicles: 64,
            displays: 64,
            other: 64,
            hysteresis: 4,
            update_interval_ticks: 4,
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Performance {
    pub spawn_animals: bool,
    pub spawn_monsters: bool,
    pub spawn_water_animals: bool,
    pub spawn_ambient: bool,
    pub trident_despawn_rate: u32,
    pub max_unacked_chunk_batches: u8,
    pub mob_spawner_tick_rate: u16,

    pub piston_push_limit: usize,
    pub breeding_delay_ticks: i32,
    pub save_on_restart: bool,
    pub mob_spawn_range: u32,
    pub item_despawn_rate: u32,
    pub arrow_despawn_rate: u32,
    pub chunk_tasks_per_tick: u32,
    pub allow_end: bool,
}
impl Default for Performance {
    fn default() -> Self {
        Self {
            spawn_animals: true,
            spawn_monsters: true,
            spawn_water_animals: true,
            spawn_ambient: true,
            trident_despawn_rate: 1200,
            max_unacked_chunk_batches: 10,
            mob_spawner_tick_rate: 1,

            piston_push_limit: 12,
            breeding_delay_ticks: 6000,
            save_on_restart: true,
            mob_spawn_range: 8,
            item_despawn_rate: 6000,
            arrow_despawn_rate: 1200,
            chunk_tasks_per_tick: 64,
            allow_end: true,
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct MergeRadius {
    pub item: f64,
    pub exp: f64,
}
impl Default for MergeRadius {
    fn default() -> Self {
        Self {
            item: 2.5,
            exp: 3.0,
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct EntityActivationRange {
    pub animals: u32,
    pub monsters: u32,
}
impl Default for EntityActivationRange {
    fn default() -> Self {
        Self {
            animals: 32,
            monsters: 32,
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct WakeUpInactive {
    pub animals_every: u32,
    pub animals_for: u32,
    pub monsters_every: u32,
    pub monsters_for: u32,
}
impl Default for WakeUpInactive {
    fn default() -> Self {
        Self {
            animals_every: 1200,
            animals_for: 100,
            monsters_every: 400,
            monsters_for: 100,
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct ChunkGc {
    pub period_in_ticks: u32,
}
impl Default for ChunkGc {
    fn default() -> Self {
        Self {
            period_in_ticks: 600,
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct TicksPer {
    pub animal_spawns: u32,
    pub monster_spawns: u32,
    pub water_spawns: u32,
    pub ambient_spawns: u32,
}
impl Default for TicksPer {
    fn default() -> Self {
        Self {
            animal_spawns: 400,
            monster_spawns: 1,
            water_spawns: 40,
            ambient_spawns: 20,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct SpawnLimits {
    pub animals: usize,
    pub monsters: usize,
    pub water_animals: usize,
    pub water_ambient: usize,
    pub ambient: usize,
}
impl Default for SpawnLimits {
    fn default() -> Self {
        Self {
            animals: 10,
            monsters: 70,
            water_animals: 5,
            water_ambient: 20,
            ambient: 15,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(transparent)]
pub struct ChunkMobLimits(pub std::collections::BTreeMap<String, usize>);
impl Default for ChunkMobLimits {
    fn default() -> Self {
        Self([("ZOMBIE".to_owned(), 100)].into())
    }
}
#[derive(Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct SpawnerSettings {
    pub min_spawn_delay: i16,
    pub max_spawn_delay: i16,
    pub spawn_count: i16,
    pub max_nearby_entities: i16,
    pub required_player_range: i16,
    pub spawn_range: i16,
}
impl Default for SpawnerSettings {
    fn default() -> Self {
        Self {
            min_spawn_delay: 200,
            max_spawn_delay: 800,
            spawn_count: 4,
            max_nearby_entities: 6,
            required_player_range: 16,
            spawn_range: 4,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct AutoPistonConfig {
    /// Automatically break configured crops that grow or appear directly in front of a piston.
    pub enabled: bool,
    /// Delay in ticks before the piston harvests the crop in front of it.
    pub delay_ticks: u16,
    /// Whether sticky pistons also auto-harvest crops.
    pub include_sticky_piston: bool,
    /// World names where auto-piston harvesting is disabled.
    pub disabled_worlds: Vec<String>,
    /// Block registry names (with or without `minecraft:` prefix) eligible for auto-harvest.
    pub crops: Vec<String>,
}

impl Default for AutoPistonConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            delay_ticks: 10,
            include_sticky_piston: false,
            disabled_worlds: Vec::new(),
            crops: vec![
                "sugar_cane".to_owned(),
                "bamboo".to_owned(),
                "cactus".to_owned(),
                "melon".to_owned(),
                "pumpkin".to_owned(),
                "kelp".to_owned(),
                "kelp_plant".to_owned(),
            ],
        }
    }
}

impl AutoPistonConfig {
    pub fn is_world_enabled(&self, world_name: &str) -> bool {
        self.enabled
            && !self
                .disabled_worlds
                .iter()
                .any(|w| w.eq_ignore_ascii_case(world_name))
    }

    pub fn matches_crop(&self, block_name: &str) -> bool {
        let bare = block_name.strip_prefix("minecraft:").unwrap_or(block_name);
        self.crops.iter().any(|c| {
            let target = c.strip_prefix("minecraft:").unwrap_or(c);
            target.eq_ignore_ascii_case(bare)
        })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct MobAiConfig {
    /// Enable bounded 3D A* pathfinding for ground and climbing mobs.
    pub astar_enabled: bool,
    /// Maximum A* node expansions per path query (16-512).
    pub astar_max_expansions: usize,
    /// Ticks between A* path recalculations per mob (4-100).
    pub astar_repath_interval_ticks: u8,
    /// Enable 3D smooth steering and idle wandering for flying and aquatic mobs.
    pub flying_and_aquatic_ai: bool,
    /// Enable Skeleton, Stray, and Bogged sideways strafing while aiming.
    pub skeleton_strafing: bool,
    /// Enable Spider and Cave Spider wall climbing and leaping pounce.
    pub spider_climbing_and_leap: bool,
    /// Enable Enderman combat/water teleportation and projectile immunity.
    pub enderman_teleport: bool,
    /// Number of fireballs fired per Blaze volley (1-5).
    pub blaze_volley_count: u8,
    /// Allow Ghast fireballs and Wither skulls to explode blocks on impact.
    pub boss_and_ghast_griefing: bool,
    /// Enable Ender Dragon, Wither, and Warden boss AI and BossBar synchronization.
    pub boss_ai_enabled: bool,
    /// Enable the Warden AI system (vibration sensing, sniffing, Darkness, anger, Sonic Boom, burrowing).
    pub warden_ai_enabled: bool,
    /// Enable Warden wall-penetrating Sonic Boom attack and Darkness pulse.
    pub warden_sonic_boom: bool,
    /// Enable workstation-based Villager professions and XP trade leveling.
    pub villager_professions_and_leveling: bool,
    /// Enable experimental biome-specific librarian and armorer offers.
    pub villager_trade_rebalance: bool,
    /// Maximum uses per villager trade offer before locking (1-64).
    pub villager_trade_limit: i32,
}

impl Default for MobAiConfig {
    fn default() -> Self {
        Self {
            astar_enabled: true,
            astar_max_expansions: 160,
            astar_repath_interval_ticks: 16,
            flying_and_aquatic_ai: true,
            skeleton_strafing: true,
            spider_climbing_and_leap: true,
            enderman_teleport: true,
            blaze_volley_count: 3,
            boss_and_ghast_griefing: true,
            boss_ai_enabled: true,
            warden_ai_enabled: true,
            warden_sonic_boom: true,
            villager_professions_and_leveling: true,
            villager_trade_rebalance: false,
            villager_trade_limit: 16,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct RedstoneConfig {
    /// Enable Redstone Comparator analog signal reading and compare/subtract modes.
    pub comparator_enabled: bool,
    /// Enable redstone-triggered Dispenser automation.
    pub dispenser_enabled: bool,
    /// Enable redstone-triggered Dropper container/item ejection.
    pub dropper_enabled: bool,
    /// Enable redstone-triggered 3x3 Crafter auto-crafting.
    pub crafter_enabled: bool,
    /// Trigger delay in ticks for Dispenser, Dropper, and Crafter (1-40).
    pub dispenser_trigger_delay_ticks: u16,
    /// Allow Dispensers to prime TNT, pour/scoop water and lava buckets, and ignite fire.
    pub dispenser_tnt_and_fluids: bool,
    /// Enable Slime/Honey sticky block pushing/pulling and movable unextended pistons.
    pub slime_honey_pistons: bool,
    /// Enable Java Edition piston quasi-connectivity (powering from 1 block above).
    pub piston_quasi_connectivity: bool,
    /// Enable Daylight Detector daylight/night analog signal output.
    pub daylight_detector_enabled: bool,
    /// Enable Sculk Sensor and Calibrated Sculk Sensor vibration detection.
    pub sculk_sensor_enabled: bool,
    /// Enable Copper Bulb 1-block T-flip-flop latching and comparator output.
    pub copper_bulb_enabled: bool,
    /// Enable Note Block instrument tuning and redstone playback.
    pub note_block_enabled: bool,
}

impl Default for RedstoneConfig {
    fn default() -> Self {
        Self {
            comparator_enabled: true,
            dispenser_enabled: true,
            dropper_enabled: true,
            crafter_enabled: true,
            dispenser_trigger_delay_ticks: 4,
            dispenser_tnt_and_fluids: true,
            slime_honey_pistons: true,
            piston_quasi_connectivity: true,
            daylight_detector_enabled: true,
            sculk_sensor_enabled: true,
            copper_bulb_enabled: true,
            note_block_enabled: true,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct WorldPhysicsConfig {
    /// Enable gravity for sand, gravel, anvils, concrete powder, and dragon eggs.
    pub falling_blocks_enabled: bool,
    /// Deal falling anvil impact damage to entities below.
    pub anvil_fall_damage: bool,
    /// Enable water and lava spreading and draining physics.
    pub fluid_flow_enabled: bool,
    /// Allow two or more adjacent water sources to form an infinite water source.
    pub infinite_water_sources: bool,
    /// Enable lava + water reactions (cobblestone, obsidian, and stone generation).
    pub lava_water_reactions: bool,
    /// Global toggle for fire spread and burnout (works alongside gamerule doFireTick).
    pub fire_spread_enabled: bool,
    /// Enable continuous area-of-effect Beacon pulsing.
    pub beacon_aoe_enabled: bool,
    /// Ticks between Beacon area effect pulses (20-600; vanilla is 80).
    pub beacon_pulse_interval_ticks: u16,
}

impl Default for WorldPhysicsConfig {
    fn default() -> Self {
        Self {
            falling_blocks_enabled: true,
            anvil_fall_damage: true,
            fluid_flow_enabled: true,
            infinite_water_sources: true,
            lava_water_reactions: true,
            fire_spread_enabled: true,
            beacon_aoe_enabled: true,
            beacon_pulse_interval_ticks: 80,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct SurvivalConfig {
    /// Enable underwater air supply drain and drowning damage.
    pub drowning_enabled: bool,
    /// Enable fire, lava, campfire, and magma block environmental hazards.
    pub fire_and_lava_hazards: bool,
    /// Enable powder snow freezing progression and freeze damage.
    pub powder_snow_freezing: bool,
    /// Enable cactus and sweet berry bush contact damage.
    pub cactus_and_berry_damage: bool,
    /// Enable suffocation damage inside solid opaque blocks.
    pub suffocation_damage: bool,
    /// Enable void damage below Y = -64.
    pub void_damage_enabled: bool,
    /// Enable active Shield blocking against attacks and projectiles.
    pub shield_blocking_enabled: bool,
    /// Enable Totem of Undying lethal-damage rescue.
    pub totem_of_undying_enabled: bool,
    /// Use full vanilla armor defense + toughness + specialized protection formula.
    pub vanilla_armor_formula: bool,
    /// Skyblock Heavy Core drop chance from player-killed Breeze mobs (0.0 disables).
    pub skyblock_heavy_core_breeze_chance: f64,
}

impl Default for SurvivalConfig {
    fn default() -> Self {
        Self {
            drowning_enabled: true,
            fire_and_lava_hazards: true,
            powder_snow_freezing: true,
            cactus_and_berry_damage: true,
            suffocation_damage: true,
            void_damage_enabled: true,
            shield_blocking_enabled: true,
            totem_of_undying_enabled: true,
            vanilla_armor_formula: true,
            skyblock_heavy_core_breeze_chance: 0.075,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct MinecartConfig {
    pub minecart: bool,
    pub chest_minecart: bool,
    pub hopper_minecart: bool,
    pub furnace_minecart: bool,
    pub tnt_minecart: bool,
    pub command_block_minecart: bool,
    pub spawner_minecart: bool,
}

impl Default for MinecartConfig {
    fn default() -> Self {
        Self {
            minecart: true,
            chest_minecart: true,
            hopper_minecart: true,
            furnace_minecart: true,
            tnt_minecart: true,
            command_block_minecart: true,
            spawner_minecart: true,
        }
    }
}

impl MinecartConfig {
    pub fn enabled(&self, name: &str) -> bool {
        match name {
            "minecart" => self.minecart,
            "chest_minecart" => self.chest_minecart,
            "hopper_minecart" => self.hopper_minecart,
            "furnace_minecart" => self.furnace_minecart,
            "tnt_minecart" => self.tnt_minecart,
            "command_block_minecart" => self.command_block_minecart,
            "spawner_minecart" => self.spawner_minecart,
            _ => true,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct GameplayConfig {
    /// Maximum anvil level cost before "Too Expensive!" (0 = unlimited, vanilla = 40).
    pub anvil_max_level_cap: i16,
    /// Chance for an anvil to degrade by one damage stage on each use (0.0 = unbreakable, vanilla = 0.12).
    pub anvil_break_chance: f64,
    /// Allow mining mob spawners with Silk Touch to drop the configured spawner item (Purpur-style).
    pub silk_touch_spawners: bool,
    /// Drop vanilla experience orbs (15-43 XP) when breaking a mob spawner block.
    pub spawner_break_xp_enabled: bool,
    /// Multiplier applied to furnace, smoker, and blast furnace cook speed (0.1-20.0; 2.0 = 2x faster).
    pub furnace_cook_speed_multiplier: f64,
    /// Multiplier applied to furnace fuel burn duration (0.1-20.0).
    pub furnace_fuel_duration_multiplier: f64,
    /// Global multiplier for spawned XP orb amounts (0.0-100.0; vanilla = 1.0).
    pub xp_drop_multiplier: f64,
    /// Durability repaired per 1 XP point by Mending (1-100; vanilla = 2).
    pub mending_xp_to_durability_ratio: u16,
    /// Self-damage dealt when an Ender Pearl lands (0.0-100.0; vanilla = 5.0).
    pub ender_pearl_damage: f32,
    /// Random teleportation radius in blocks for Chorus Fruit (1.0-64.0; vanilla = 8.0).
    pub chorus_fruit_teleport_radius: f64,
    /// Allow natural lightning strikes to ignite fire on solid blocks.
    pub lightning_fire_enabled: bool,
    /// Enable vanilla twice-daily Villager trade restocking.
    pub villager_restock_enabled: bool,
    /// Enable dynamic Villager trade demand price inflation.
    pub villager_demand_pricing: bool,
    /// Enable natural Iron Golem spawning around clustered Villagers.
    pub iron_golem_natural_spawning: bool,
    /// Allow primed TNT explosions to destroy blocks.
    pub tnt_block_damage: bool,
}

impl Default for GameplayConfig {
    fn default() -> Self {
        Self {
            anvil_max_level_cap: 40,
            anvil_break_chance: 0.12,
            silk_touch_spawners: false,
            spawner_break_xp_enabled: true,
            furnace_cook_speed_multiplier: 1.0,
            furnace_fuel_duration_multiplier: 1.0,
            xp_drop_multiplier: 1.0,
            mending_xp_to_durability_ratio: 2,
            ender_pearl_damage: 5.0,
            chorus_fruit_teleport_radius: 8.0,
            lightning_fire_enabled: true,
            villager_restock_enabled: true,
            villager_demand_pricing: true,
            iron_golem_natural_spawning: true,
            tnt_block_damage: true,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct BlocksConfig {
    /// Allow Creeper explosions to destroy blocks (works alongside gamerule mobGriefing).
    pub creeper_block_damage: bool,
    /// Allow End Crystal explosions to destroy blocks.
    pub end_crystal_block_damage: bool,
    /// Enable natural Copper oxidation over time.
    pub copper_oxidation_enabled: bool,
    /// Allow Frost Walker frosted ice to melt over time.
    pub frosted_ice_melt_enabled: bool,
    /// Maximum water blocks absorbed by a single Sponge (1-1024; vanilla = 65).
    pub sponge_absorption_limit: usize,
    /// Maximum Manhattan BFS depth for Sponge absorption (1-16; vanilla = 6).
    pub sponge_absorption_radius: u8,
    /// Default cooking time in ticks for items on Campfires (20-12000; vanilla = 600).
    pub campfire_cook_time_ticks: u16,
    /// Maximum number of Bees that can occupy one Beehive or Bee Nest (1-16; vanilla = 3).
    pub beehive_max_occupants: usize,
    /// Default TNT fuse duration in ticks (1-1200; vanilla = 80).
    pub tnt_fuse_ticks: u32,
}

impl Default for BlocksConfig {
    fn default() -> Self {
        Self {
            creeper_block_damage: true,
            end_crystal_block_damage: true,
            copper_oxidation_enabled: true,
            frosted_ice_melt_enabled: true,
            sponge_absorption_limit: 65,
            sponge_absorption_radius: 6,
            campfire_cook_time_ticks: 600,
            beehive_max_occupants: 3,
            tnt_fuse_ticks: 80,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct EntitiesConfig {
    /// Generate natural weapons and armor on eligible hostile mobs.
    pub mob_natural_equipment_enabled: bool,
    /// Base drop chance for mob natural equipment on player kill (0.0-1.0; vanilla = 0.085).
    pub mob_equipment_drop_chance: f64,
    /// Maximum Looting enchantment level applied to mob drop bonuses (0-10; vanilla = 3).
    pub looting_max_level: u8,
    /// Allow Iron Golems to drop Poppies on death (disable to reduce iron farm clutter).
    pub iron_golem_poppy_drop: bool,
    /// Allow hostile mob spawners to spawn regardless of daylight/sky exposure.
    pub spawner_ignore_light_level: bool,
    /// Allow mobs spawned by mob spawners to drop experience orbs on death.
    pub spawner_mob_xp_enabled: bool,
    /// Cooldown in ticks between Sniffer digging cycles (20-72000; vanilla = 9600).
    pub sniffer_dig_cooldown_ticks: i32,
    /// Cooldown in ticks between Allay amethyst duplications (20-72000; vanilla = 6000).
    pub allay_duplication_cooldown_ticks: i32,
    /// Minimum fishing bite wait time in ticks before Lure reduction (20-2400; vanilla = 100).
    pub fishing_min_wait_ticks: i32,
    /// Maximum fishing bite wait time in ticks before Lure reduction (min..=6000; vanilla = 600).
    pub fishing_max_wait_ticks: i32,
}

impl Default for EntitiesConfig {
    fn default() -> Self {
        Self {
            mob_natural_equipment_enabled: true,
            mob_equipment_drop_chance: 0.085,
            looting_max_level: 3,
            iron_golem_poppy_drop: true,
            spawner_ignore_light_level: false,
            spawner_mob_xp_enabled: true,
            sniffer_dig_cooldown_ticks: 9600,
            allay_duplication_cooldown_ticks: 6000,
            fishing_min_wait_ticks: 100,
            fishing_max_wait_ticks: 600,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct CombatConfig {
    /// Post-hit hurt invulnerability duration in ticks (0-100; vanilla = 10).
    pub hurt_invulnerability_ticks: i32,
    /// Damage multiplier for melee critical hits (1.0-5.0; vanilla = 1.5).
    pub critical_hit_multiplier: f32,
    /// Duration in ticks that an Axe hit disables a blocking Shield (0-600; vanilla = 100).
    pub shield_disable_ticks: u16,
    /// Enable Java Edition sword sweeping AoE attacks.
    pub sweep_attack_enabled: bool,
    /// Allow firework rockets with stars to deal blast damage.
    pub firework_rocket_damage_enabled: bool,
    /// Multiplier applied to explosion knockback impulse (0.0-5.0; vanilla = 1.0).
    pub explosion_knockback_multiplier: f64,
}

impl Default for CombatConfig {
    fn default() -> Self {
        Self {
            hurt_invulnerability_ticks: 10,
            critical_hit_multiplier: 1.5,
            shield_disable_ticks: 100,
            sweep_attack_enabled: true,
            firework_rocket_damage_enabled: true,
            explosion_knockback_multiplier: 1.0,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct LimitsConfig {
    /// Hard cap on total non-player entities allowed to spawn in one chunk (0 = unlimited).
    pub max_entities_per_chunk: usize,
    /// Hard cap on dropped item entity stacks allowed in one chunk (0 = unlimited).
    pub max_items_per_chunk: usize,
    /// Maximum allowed explosion power to prevent lag bombs (0.5-64.0; vanilla TNT = 4.0).
    pub explosion_max_power: f32,
    /// Maximum entries kept in the serialized chunk packet cache (64-65536; default = 4096).
    pub chunk_packet_cache_max_entries: usize,
}

impl Default for LimitsConfig {
    fn default() -> Self {
        Self {
            max_entities_per_chunk: 0,
            max_items_per_chunk: 0,
            explosion_max_power: 16.0,
            chunk_packet_cache_max_entries: 4096,
        }
    }
}
