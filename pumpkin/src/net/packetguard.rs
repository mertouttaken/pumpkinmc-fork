//! Admission and per-session limits. No packet contents or peer addresses are logged.
use super::Client;
use pumpkin_config::packetguard::Settings;
use pumpkin_protocol::{ConnectionState, MAX_PACKET_DATA_SIZE, MAX_PACKET_SIZE, RawPacket};
use pumpkin_util::text::TextComponent;
use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{
        Arc, LazyLock, Mutex, RwLock,
        atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

static NAMES: LazyLock<HashMap<String, Vec<String>>> = LazyLock::new(|| {
    let json: serde_json::Value =
        serde_json::from_str(include_str!("../../../assets/packets.json"))
            .expect("protocol registry");
    serde_json::from_value(json["serverbound"].clone()).expect("serverbound packet registry")
});
fn stage(state: ConnectionState) -> &'static str {
    match state {
        ConnectionState::HandShake => "handshake",
        ConnectionState::Status => "status",
        ConnectionState::Login | ConnectionState::Transfer => "login",
        ConnectionState::Config => "config",
        ConnectionState::Play => "play",
    }
}
type Key = (&'static str, i32);
pub(crate) struct Policy {
    pub cfg: Settings,
    rates: HashMap<Key, u32>,
}
impl Policy {
    fn new(cfg: Settings) -> Result<Self, String> {
        if cfg.max_frame_bytes > MAX_PACKET_SIZE || cfg.max_decoded_bytes > MAX_PACKET_DATA_SIZE {
            return Err("Configured maximum exceeds protocol limit".into());
        }
        let mut rates = HashMap::new();
        for (name, limit) in &cfg.limits {
            let (group, packet) = name
                .split_once('.')
                .ok_or_else(|| format!("Expected stage.packet: {name}"))?;
            let (stage, names) = NAMES
                .get_key_value(group)
                .ok_or_else(|| format!("Unknown stage: {group}"))?;
            let id = names
                .iter()
                .position(|n| n == packet)
                .ok_or_else(|| format!("Unknown packet: {name}"))?;
            rates.insert((stage.as_str(), id as i32), *limit);
        }
        Ok(Self { cfg, rates })
    }
    pub fn bounds(&self) -> (u64, usize) {
        if self.cfg.enabled {
            (self.cfg.max_frame_bytes, self.cfg.max_decoded_bytes)
        } else {
            (MAX_PACKET_SIZE, MAX_PACKET_DATA_SIZE)
        }
    }
}
static LIVE: LazyLock<RwLock<Arc<Policy>>> = LazyLock::new(|| {
    RwLock::new(Arc::new(
        Policy::new(
            Settings::parse(pumpkin_config::packetguard::TEMPLATE).expect("PacketGuard defaults"),
        )
        .expect("PacketGuard registry"),
    ))
});
pub(crate) fn reload() -> Result<(), String> {
    let next = Policy::new(Settings::load()?)?;
    *LIVE.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(next);
    Ok(())
}
pub(crate) fn current() -> Arc<Policy> {
    LIVE.read().unwrap_or_else(|e| e.into_inner()).clone()
}

static PENDING: AtomicUsize = AtomicUsize::new(0);
static BLOCKED: AtomicU64 = AtomicU64::new(0);
static PACKETS: AtomicU64 = AtomicU64::new(0);
static EXCESS: AtomicU64 = AtomicU64::new(0);
static KICKS: AtomicU64 = AtomicU64::new(0);
static INVALID: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
struct Bucket {
    used: f64,
    last: Option<Instant>,
}
impl Bucket {
    fn allow(&mut self, now: Instant, rate: u32, burst: u32, cost: usize) -> bool {
        if rate == 0 {
            return true;
        }
        let elapsed = self
            .last
            .replace(now)
            .map_or(0., |t| now.saturating_duration_since(t).as_secs_f64());
        let rate = f64::from(rate);
        self.used = (self.used - elapsed * rate).max(0.);
        if self.used + cost as f64 > rate * f64::from(burst) {
            return false;
        }
        self.used += cost as f64;
        true
    }
}
#[derive(Default)]
struct Peer {
    connect: Bucket,
    login: Bucket,
}
#[derive(Default)]
struct Peers {
    map: HashMap<IpAddr, Peer>,
    swept: Option<Instant>,
}
static PEERS: LazyLock<Mutex<Peers>> = LazyLock::new(Default::default);
fn admit(ip: IpAddr, login: bool, c: &Settings) -> bool {
    let rate = if login {
        c.logins_per_ip_per_second
    } else {
        c.connections_per_ip_per_second
    };
    if !c.enabled || rate == 0 {
        return true;
    }
    let now = Instant::now();
    let mut peers = PEERS.lock().unwrap_or_else(|e| e.into_inner());
    if peers
        .swept
        .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(30))
    {
        peers.map.retain(|_, p| {
            [p.connect.last, p.login.last]
                .into_iter()
                .flatten()
                .any(|t| now.duration_since(t) < Duration::from_secs(120))
        });
        peers.swept = Some(now);
    }
    let ip = ip.to_canonical();
    if peers.map.len() >= 16384 && !peers.map.contains_key(&ip) {
        return false;
    }
    let p = peers.map.entry(ip).or_default();
    let bucket = if login { &mut p.login } else { &mut p.connect };
    bucket.allow(now, rate, c.burst_seconds, 1)
}
pub(crate) struct Admission {
    pub timeout: Option<Duration>,
}
impl Drop for Admission {
    fn drop(&mut self) {
        PENDING.fetch_sub(1, Relaxed);
    }
}
pub(crate) fn accept(ip: IpAddr) -> Option<Admission> {
    let policy = current();
    let c = &policy.cfg;
    if !admit(ip, false, c)
        || PENDING
            .fetch_update(Relaxed, Relaxed, |n| {
                (!c.enabled || n < c.max_pending_connections).then_some(n + 1)
            })
            .is_err()
    {
        BLOCKED.fetch_add(1, Relaxed);
        return None;
    }
    Some(Admission {
        timeout: c
            .enabled
            .then(|| Duration::from_secs(c.login_timeout_seconds)),
    })
}
#[derive(Default)]
pub(super) struct Traffic {
    count: Bucket,
    bytes: Bucket,
    per_type: HashMap<Key, Bucket>,
    score: f64,
    updated: Option<Instant>,
    last_warn: Option<Instant>,
}
#[derive(PartialEq, Debug)]
enum Decision {
    Allow,
    Warn,
    Kick,
}
impl Traffic {
    fn check(&mut self, policy: &Policy, key: Key, bytes: usize, now: Instant) -> Decision {
        let c = &policy.cfg;
        let overall = self
            .count
            .allow(now, c.packets_per_second, c.burst_seconds, 1);
        let volume = self
            .bytes
            .allow(now, c.bytes_per_second, c.burst_seconds, bytes);
        let specific = policy.rates.get(&key).is_none_or(|rate| {
            self.per_type
                .entry(key)
                .or_default()
                .allow(now, *rate, c.burst_seconds, 1)
        });
        let elapsed = self
            .updated
            .replace(now)
            .map_or(0., |t| now.saturating_duration_since(t).as_secs_f64());
        self.score = (self.score - elapsed * f64::from(c.decay_per_second)).max(0.);
        if overall && volume && specific {
            return Decision::Allow;
        }
        EXCESS.fetch_add(1, Relaxed);
        self.score = (self.score + 1.).min(f64::from(c.kick_score));
        if !c.monitor_only && self.score >= f64::from(c.kick_score) {
            return Decision::Kick;
        }
        if self.score >= f64::from(c.warn_score)
            && self.last_warn.is_none_or(|t| {
                now.duration_since(t) >= Duration::from_secs(c.warning_cooldown_seconds)
            })
        {
            self.last_warn = Some(now);
            return Decision::Warn;
        }
        Decision::Allow
    }
}
impl Client {
    pub(super) async fn guard_close(&self, message: &str) {
        if !matches!(
            self.connection_state.load(),
            ConnectionState::HandShake | ConnectionState::Status
        ) {
            let _ = tokio::time::timeout(
                Duration::from_secs(2),
                self.kick(TextComponent::text(message.to_owned())),
            )
            .await;
        }
        self.close();
    }
    pub(super) async fn invalid_frame(&self) {
        INVALID.fetch_add(1, Relaxed);
        self.guard_close(&current().cfg.invalid_message).await;
    }
    pub(super) async fn inspect_packet(&self, packet: &RawPacket) -> bool {
        let policy = current();
        let c = &policy.cfg;
        if !c.enabled {
            return true;
        }
        let state = self.connection_state.load();
        let phase = stage(state);
        let Some(name) = NAMES[phase].get(packet.id as usize) else {
            self.invalid_frame().await;
            return false;
        };
        PACKETS.fetch_add(1, Relaxed);
        if phase == "login" && name == "hello" && !admit(self.socket_ip, true, c) {
            BLOCKED.fetch_add(1, Relaxed);
            self.guard_close(&c.login_message).await;
            return false;
        }
        let decision = self
            .traffic
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .check(
                &policy,
                (phase, packet.id),
                packet.payload.len() + 1,
                Instant::now(),
            );
        match decision {
            Decision::Allow => true,
            Decision::Warn => {
                if c.log_warnings {
                    log::warn!(
                        "PacketGuard client={} packet={phase}.{name} monitor={}",
                        self.id,
                        c.monitor_only
                    );
                }
                if !c.monitor_only
                    && state == ConnectionState::Play
                    && !self.play_paused()
                    && !c.warning_message.is_empty()
                {
                    let text = TextComponent::text(c.warning_message.clone());
                    self.enqueue_packet(&pumpkin_protocol::client::play::CSystemChatMessage::new(
                        &text, true,
                    ))
                    .await;
                }
                true
            }
            Decision::Kick => {
                KICKS.fetch_add(1, Relaxed);
                if c.log_warnings {
                    log::warn!(
                        "PacketGuard disconnect client={} packet={phase}.{name}",
                        self.id
                    );
                }
                self.guard_close(&c.kick_message).await;
                false
            }
        }
    }
}
pub(crate) fn status() -> String {
    let p = current();
    let c = &p.cfg;
    let mode = if !c.enabled {
        "kapalı"
    } else if c.monitor_only {
        "izleme"
    } else {
        "aktif"
    };
    format!(
        "PacketGuard {mode} | {} paket/sn | {} tür kuralı | Bekleyen {} | İncelenen {} | Aşım {} | Kick {} | Reddedilen giriş {} | Geçersiz paket {}",
        c.packets_per_second,
        p.rates.len(),
        PENDING.load(Relaxed),
        PACKETS.load(Relaxed),
        EXCESS.load(Relaxed),
        KICKS.load(Relaxed),
        BLOCKED.load(Relaxed),
        INVALID.load(Relaxed)
    )
}
pub(crate) fn reset() {
    for v in [&BLOCKED, &PACKETS, &EXCESS, &KICKS, &INVALID] {
        v.store(0, Relaxed);
    }
}
