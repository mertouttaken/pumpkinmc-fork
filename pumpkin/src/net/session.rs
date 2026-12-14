//! Per-connection protocol 769 exchanges. Blocking plugin listeners can append
//! actions to SessionEvent before login success or configuration completion.
use super::{Client, GameProfile};
use crate::plugin::emit;
use pumpkin_macros::Event;
use pumpkin_protocol::{
    ClientPacket, ConnectionState,
    client::{config, login, play},
    codec::identifier::Identifier,
    codec::var_int::VarInt,
    ser::ReadingError,
};
use pumpkin_util::text::TextComponent;
use std::time::{Duration, Instant};
use std::{
    collections::{HashMap, HashSet},
    sync::atomic::{AtomicBool, Ordering},
};
use tokio::sync::Mutex;
use uuid::Uuid;

const SESSION_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Clone)]
pub enum SessionMessage {
    Ready,
    Cookie(Identifier, Option<Box<[u8]>>),
    QueryAnswer(Identifier, Option<Box<[u8]>>),
    Payload(Identifier, Box<[u8]>),
}

#[derive(Clone)]
pub enum SessionAction {
    RequestCookie(Identifier),
    StoreCookie(Identifier, Vec<u8>),
    LoginQuery(Identifier, Vec<u8>),
    Payload(Identifier, Vec<u8>),
    RemovePack(Option<Uuid>),
    ReportDetails(Vec<(String, String)>),
    Transfer(String, u16),
}

#[derive(Clone, Event)]
pub struct SessionEvent {
    pub client_id: usize,
    pub stage: ConnectionState,
    pub message: SessionMessage,
    pub actions: Vec<SessionAction>,
}

#[derive(Default)]
pub(super) struct Session {
    pub velocity_id: Mutex<Option<i32>>,
    pub login_started: AtomicBool,
    pub login_sent: AtomicBool,
    pub encryption_received: AtomicBool,
    pub waiting_ack: AtomicBool,
    pub pause_started: crossbeam::atomic::AtomicCell<Option<std::time::Instant>>,
    pub paused: AtomicBool,
    pub output: Mutex<()>,
    pub config_finished: AtomicBool,
    pub(super) cookies: Mutex<HashMap<Identifier, (ConnectionState, Instant)>>,
    queries: Mutex<HashMap<i32, Identifier>>,
    packs: Mutex<HashMap<Uuid, Pack>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Progress {
    Offered,
    Accepted,
    Downloaded,
    Loaded,
}

struct Pack {
    required: bool,
    progress: Progress,
    offered_at: Instant,
}

fn valid(key: &Identifier) -> bool {
    let allowed =
        |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-');
    !key.namespace.is_empty()
        && !key.path.is_empty()
        && key.namespace.len() + key.path.len() < 32767
        && key.namespace.bytes().all(allowed)
        && key.path.bytes().all(|b| allowed(b) || b == b'/')
}

impl Client {
    pub(super) async fn session_event(&self, message: SessionMessage) {
        let event = emit(SessionEvent {
            client_id: self.id,
            stage: self.connection_state.load(),
            message,
            actions: Vec::new(),
        })
        .await;
        for action in event.actions {
            if !self.session_action(event.stage, action).await {
                log::warn!("Rejected invalid session action for client {}", self.id);
            }
        }
    }

    async fn send_session_packet<P: ClientPacket>(
        &self,
        stage: ConnectionState,
        packet: &P,
    ) -> bool {
        if stage == ConnectionState::Play {
            self.try_enqueue_play(packet).await
        } else {
            self.send_control(packet).await;
            !self.closed.load(Ordering::Acquire)
        }
    }

    /// Submit a play-stage action from a plugin. Other stages use SessionEvent.
    pub async fn play_action(&self, action: SessionAction) -> bool {
        if self.connection_state.load() != ConnectionState::Play
            || self.session.paused.load(Ordering::Acquire)
        {
            return false;
        }
        self.session_action(ConnectionState::Play, action).await
    }

    async fn session_action(&self, stage: ConnectionState, action: SessionAction) -> bool {
        use ConnectionState::{Config, Login, Play, Transfer};
        if stage != self.connection_state.load()
            || (stage == Config && self.session.config_finished.load(Ordering::Acquire))
        {
            return false;
        }
        match action {
            SessionAction::RequestCookie(key) if valid(&key) => {
                let mut pending = self.session.cookies.lock().await;
                if self.connection_state.load() != stage
                    || pending.len() >= 64
                    || pending.contains_key(&key)
                    || (self.packs_requested.load(Ordering::Acquire) && stage == Config)
                    || self.play_paused() && stage == Play
                {
                    return false;
                }
                pending.insert(key.clone(), (stage, Instant::now()));
                drop(pending);
                let sent = match stage {
                    Login | Transfer => {
                        self.send_session_packet(stage, &login::CLoginCookieRequest::new(&key))
                            .await
                    }
                    Config => {
                        self.send_session_packet(stage, &config::CCookieRequest::new(&key))
                            .await
                    }
                    Play => {
                        self.send_session_packet(stage, &play::CPlayCookieRequest::new(&key))
                            .await
                    }
                    _ => false,
                };
                if !sent {
                    self.session.cookies.lock().await.remove(&key);
                }
                sent
            }
            SessionAction::LoginQuery(key, data)
                if matches!(stage, Login | Transfer) && valid(&key) && data.len() <= 1048576 =>
            {
                let mut pending = self.session.queries.lock().await;
                if pending.len() >= 64 {
                    return false;
                }
                let mut id = rand::random::<i32>();
                while pending.contains_key(&id) {
                    id = rand::random();
                }
                pending.insert(id, key.clone());
                drop(pending);
                self.send_session_packet(
                    stage,
                    &login::CLoginPluginRequest::new(VarInt(id), &key.to_string(), &data),
                )
                .await
            }
            SessionAction::StoreCookie(key, data) if valid(&key) && data.len() <= 5120 => {
                match stage {
                    Config => {
                        self.send_session_packet(stage, &config::CStoreCookie::new(&key, &data))
                            .await
                    }
                    Play => {
                        self.send_session_packet(stage, &play::CStoreCookie::new(&key, &data))
                            .await
                    }
                    _ => false,
                }
            }
            SessionAction::Payload(key, data) if valid(&key) && data.len() <= 1048576 => {
                match stage {
                    Config => {
                        self.send_session_packet(
                            stage,
                            &config::CPluginMessage::new(&key.to_string(), &data),
                        )
                        .await
                    }
                    Play => {
                        self.send_session_packet(
                            stage,
                            &play::CPlayPayload {
                                channel: &key.to_string(),
                                data: &data,
                            },
                        )
                        .await
                    }
                    _ => false,
                }
            }
            SessionAction::Transfer(host, port)
                if port != 0 && !host.is_empty() && host.len() <= 255 =>
            {
                match stage {
                    Config => {
                        self.send_session_packet(
                            stage,
                            &config::CTransfer::new(&host, &VarInt(port.into())),
                        )
                        .await
                    }
                    Play => {
                        self.send_session_packet(
                            stage,
                            &play::CTransfer::new(&host, VarInt(port.into())),
                        )
                        .await
                    }
                    _ => false,
                }
            }
            SessionAction::ReportDetails(entries) => {
                let mut keys = HashSet::new();
                if entries.len() > 32
                    || entries.iter().any(|(key, value)| {
                        key.encode_utf16().count() > 128
                            || value.encode_utf16().count() > 4096
                            || !keys.insert(key)
                    })
                {
                    return false;
                }
                let count = VarInt(entries.len() as i32);
                match stage {
                    Config => {
                        self.send_session_packet(
                            stage,
                            &config::CReportDetails {
                                count,
                                entries: &entries,
                            },
                        )
                        .await
                    }
                    Play => {
                        self.send_session_packet(
                            stage,
                            &play::CReportDetails {
                                count,
                                entries: &entries,
                            },
                        )
                        .await
                    }
                    _ => false,
                }
            }
            SessionAction::RemovePack(id) => {
                let sent = match stage {
                    Config => {
                        self.send_session_packet(stage, &config::CRemoveResourcePack { id })
                            .await
                    }
                    Play => {
                        self.send_session_packet(stage, &play::CRemoveResourcePack { id })
                            .await
                    }
                    _ => false,
                };
                if sent {
                    self.session
                        .packs
                        .lock()
                        .await
                        .retain(|key, _| id.is_some_and(|id| *key != id));
                }
                sent
            }
            _ => false,
        }
    }

    pub(crate) async fn cookie_answer(
        &self,
        key: Identifier,
        payload: Option<Box<[u8]>>,
    ) -> Result<(), ReadingError> {
        let stage = self.connection_state.load();
        if self
            .session
            .cookies
            .lock()
            .await
            .remove(&key)
            .map(|(stage, _)| stage)
            != Some(stage)
        {
            return Err(ReadingError::Message("Unexpected cookie response".into()));
        }
        self.session_event(SessionMessage::Cookie(key, payload))
            .await;
        match stage {
            ConnectionState::Login | ConnectionState::Transfer => self.resume_login().await,
            ConnectionState::Config => self.advance_configuration().await,
            _ => {}
        }
        Ok(())
    }

    pub(super) async fn query_answer(
        &self,
        id: i32,
        data: Option<Box<[u8]>>,
    ) -> Result<(), ReadingError> {
        let channel = self
            .session
            .queries
            .lock()
            .await
            .remove(&id)
            .ok_or_else(|| ReadingError::Message("Unexpected login response".into()))?;
        self.session_event(SessionMessage::QueryAnswer(channel, data))
            .await;
        self.resume_login().await;
        Ok(())
    }

    async fn resume_login(&self) {
        if let Some(profile) = self.gameprofile.lock().await.as_ref() {
            self.send_login_when_ready(profile).await;
        }
    }

    pub(super) async fn send_login_when_ready(&self, profile: &GameProfile) {
        if self.session.cookies.lock().await.is_empty()
            && self.session.queries.lock().await.is_empty()
            && !self.session.login_sent.swap(true, Ordering::AcqRel)
        {
            self.send_control(&login::CLoginSuccess::new(
                &profile.id,
                &profile.name,
                &profile.properties,
            ))
            .await;
        }
    }

    pub(super) async fn expect_pack(&self, id: Uuid, required: bool) -> bool {
        let mut packs = self.session.packs.lock().await;
        if packs.len() >= 64
            || packs.contains_key(&id)
            || (self.play_paused() && self.connection_state.load() == ConnectionState::Play)
        {
            return false;
        }
        packs.insert(
            id,
            Pack {
                required,
                progress: Progress::Offered,
                offered_at: Instant::now(),
            },
        );
        true
    }

    pub async fn push_play_pack(
        &self,
        id: Uuid,
        url: &str,
        hash: &str,
        required: bool,
        prompt: Option<TextComponent>,
    ) -> bool {
        if self.connection_state.load() != ConnectionState::Play
            || url.len() > 32767
            || hash.len() > 40
            || !self.expect_pack(id, required).await
        {
            return false;
        }
        if !self
            .try_enqueue_play(&play::CPlayAddResourcePack::new(
                &id, url, hash, required, prompt,
            ))
            .await
        {
            self.session.packs.lock().await.remove(&id);
            return false;
        }
        true
    }

    pub(crate) async fn expire_session_requests(&self) {
        let expired_cookie = self
            .session
            .cookies
            .lock()
            .await
            .values()
            .any(|(_, sent)| sent.elapsed() >= SESSION_TIMEOUT);
        let expired_pack = self.session.packs.lock().await.values().any(|pack| {
            pack.progress != Progress::Loaded && pack.offered_at.elapsed() >= SESSION_TIMEOUT
        });
        if expired_cookie || expired_pack {
            self.kick(TextComponent::text("Session request timed out"))
                .await;
        }
    }

    pub(super) async fn has_active_pack_request(&self) -> bool {
        self.session
            .packs
            .lock()
            .await
            .values()
            .any(|pack| pack.progress != Progress::Loaded)
    }

    pub(super) async fn advance_configuration(&self) {
        if !self.closed.load(Ordering::Acquire)
            && self.session.cookies.lock().await.is_empty()
            && !self.has_active_pack_request().await
        {
            self.send_known_packs().await;
        }
    }

    pub(crate) async fn pack_status(&self, id: Uuid, status: i32) -> bool {
        use Progress::{Accepted, Downloaded, Loaded, Offered};
        let mut packs = self.session.packs.lock().await;
        let Some(pack) = packs.get_mut(&id) else {
            return false;
        };
        match (pack.progress, status) {
            (Offered, 3) => pack.progress = Accepted,
            (Accepted, 4) => pack.progress = Downloaded,
            (Accepted | Downloaded, 0) => pack.progress = Loaded,
            (Offered, 1 | 2 | 5 | 7) | (Accepted | Downloaded, 2 | 5 | 6 | 7) => {
                let required = pack.required;
                packs.remove(&id);
                drop(packs);
                if required {
                    self.kick(TextComponent::text("Required resource pack was not loaded"))
                        .await;
                }
                return true;
            }
            _ => return false,
        }
        true
    }
}
