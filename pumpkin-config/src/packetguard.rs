use serde::Deserialize;
use std::{collections::BTreeMap, fs, path::Path};
pub const TEMPLATE: &str = include_str!("../packetguard.toml");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub enabled: bool,
    pub monitor_only: bool,
    pub connections_per_ip_per_second: u32,
    pub logins_per_ip_per_second: u32,
    pub max_pending_connections: usize,
    pub login_timeout_seconds: u64,
    pub max_frame_bytes: u64,
    pub max_decoded_bytes: usize,
    pub bytes_per_second: u32,
    pub packets_per_second: u32,
    pub burst_seconds: u32,
    pub warn_score: u32,
    pub kick_score: u32,
    pub decay_per_second: u32,
    pub warning_cooldown_seconds: u64,
    pub log_warnings: bool,
    pub warning_message: String,
    pub kick_message: String,
    pub invalid_message: String,
    pub login_message: String,
    pub limits: BTreeMap<String, u32>,
}
impl Settings {
    pub fn load() -> Result<Self, String> {
        let root = Path::new(super::CONFIG_ROOT_FOLDER);
        let path = root.join("packetguard.toml");
        if !path.try_exists().map_err(|e| e.to_string())? {
            fs::create_dir_all(root).map_err(|e| e.to_string())?;
            std::io::Write::write_all(
                &mut fs::File::create_new(&path).map_err(|e| e.to_string())?,
                TEMPLATE.as_bytes(),
            )
            .map_err(|e| e.to_string())?;
        }
        let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
        Self::parse(&text)
    }
    pub fn parse(text: &str) -> Result<Self, String> {
        let s: Self =
            toml::from_str(text).map_err(|e| format!("packetguard.toml: {}", e.message()))?;
        if !(1..=60).contains(&s.burst_seconds)
            || !(1..=65536).contains(&s.max_pending_connections)
            || !(1..=3600).contains(&s.login_timeout_seconds)
            || s.warn_score == 0
            || s.warn_score >= s.kick_score
            || s.decay_per_second == 0
            || s.warning_cooldown_seconds == 0
            || s.packets_per_second == 0
            || s.bytes_per_second == 0
            || s.max_frame_bytes == 0
            || s.max_decoded_bytes == 0
            || s.limits.values().any(|v| *v == 0)
            || [
                &s.warning_message,
                &s.kick_message,
                &s.invalid_message,
                &s.login_message,
            ]
            .iter()
            .any(|v| v.len() > 1024)
        {
            return Err("Invalid PacketGuard limits, score thresholds or messages".into());
        }
        Ok(s)
    }
}
