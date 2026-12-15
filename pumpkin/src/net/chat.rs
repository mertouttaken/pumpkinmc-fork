use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::{Engine, engine::general_purpose};
use num_bigint::BigUint;
use pumpkin_config::BASIC_CONFIG;
use pumpkin_data::world::CHAT;
use pumpkin_protocol::{
    client::play::{
        CDeleteChat, CDisguisedChatMessage, CPlayerChatMessage, CPlayerInfoUpdate, ChatSessionData,
        FilterType, PackedSignature, PlayerAction, PreviousMessage,
    },
    codec::var_int::VarInt,
    ser::{NetworkReadExt, ReadingError},
};
use pumpkin_util::text::TextComponent;
use rsa::{RsaPublicKey, pkcs8::DecodePublicKey, traits::PublicKeyParts};
use serde::Deserialize;
use sha1::{Digest as _, Sha1};
use sha2::Sha256;
use uuid::Uuid;

use crate::{entity::player::Player, server::Server};

const MOJANG_PUBLIC_KEYS_URL: &str = "https://api.minecraftservices.com/publickeys";
const LAST_SEEN_SIZE: usize = 20;
const MAX_PENDING_MESSAGES: usize = 4096;
const SIGNATURE_CACHE_SIZE: usize = 128;
const MAX_PUBLIC_KEY_BYTES: usize = 512;
const MAX_KEY_SIGNATURE_BYTES: usize = 4096;
const CLOCK_SKEW_MILLIS: i64 = 120_000;

// RFC 8017 Section 9.2 DigestInfo DER prefixes.
const SHA1_DIGEST_INFO: &[u8] = &[
    0x30, 0x21, 0x30, 0x09, 0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a, 0x05, 0x00, 0x04, 0x14,
];
const SHA256_DIGEST_INFO: &[u8] = &[
    0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01, 0x05,
    0x00, 0x04, 0x20,
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MojangPublicKeysResponse {
    #[serde(default)]
    player_certificate_keys: Vec<MojangKeyEntry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MojangKeyEntry {
    public_key: String,
}

#[derive(Default)]
pub struct MojangKeyCache {
    keys: tokio::sync::Mutex<Option<Vec<RsaPublicKey>>>,
}

impl MojangKeyCache {
    pub async fn certificate_keys(&self, client: Option<&reqwest::Client>) -> Vec<RsaPublicKey> {
        if !BASIC_CONFIG.online_mode {
            return Vec::new();
        }
        let mut guard = self.keys.lock().await;
        if let Some(cached) = guard.as_ref() {
            return cached.clone();
        }
        let Some(client) = client else {
            return Vec::new();
        };
        let Ok(resp) = client.get(MOJANG_PUBLIC_KEYS_URL).send().await else {
            log::warn!("Failed to fetch Mojang player certificate public keys");
            return Vec::new();
        };
        if !resp.status().is_success() {
            log::warn!(
                "Mojang public keys endpoint returned status {}",
                resp.status()
            );
            return Vec::new();
        }
        let Ok(body) = resp.json::<MojangPublicKeysResponse>().await else {
            log::warn!("Failed to parse Mojang public keys response");
            return Vec::new();
        };
        let mut parsed = Vec::new();
        for entry in body.player_certificate_keys {
            if let Ok(der) = general_purpose::STANDARD.decode(entry.public_key.trim())
                && let Ok(key) = RsaPublicKey::from_public_key_der(&der)
            {
                parsed.push(key);
            }
        }
        if !parsed.is_empty() {
            *guard = Some(parsed.clone());
        }
        parsed
    }
}

fn verify_pkcs1v15(
    key: &RsaPublicKey,
    digest_info_prefix: &[u8],
    digest: &[u8],
    signature: &[u8],
) -> bool {
    let k = key.size();
    let t_len = digest_info_prefix.len() + digest.len();
    if signature.len() != k || k < t_len + 11 {
        return false;
    }
    let n = BigUint::from_bytes_be(&key.n().to_bytes_be());
    let e = BigUint::from_bytes_be(&key.e().to_bytes_be());
    let s = BigUint::from_bytes_be(signature);
    if s >= n {
        return false;
    }
    let m = s.modpow(&e, &n);
    let raw = m.to_bytes_be();
    if raw.len() > k {
        return false;
    }
    let mut em = vec![0u8; k];
    em[k - raw.len()..].copy_from_slice(&raw);

    let pad_len = k - t_len - 3;
    let mut expected = Vec::with_capacity(k);
    expected.push(0x00);
    expected.push(0x01);
    expected.resize(2 + pad_len, 0xff);
    expected.push(0x00);
    expected.extend_from_slice(digest_info_prefix);
    expected.extend_from_slice(digest);

    // Constant-time comparison over the full modulus buffer.
    let mut diff = 0u8;
    for (&a, &b) in em.iter().zip(expected.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis().min(i64::MAX as u128) as i64)
}

#[derive(Clone)]
pub struct VerifiedChatSession {
    pub session_id: Uuid,
    pub expires_at: i64,
    pub public_key_der: Box<[u8]>,
    pub key_signature: Box<[u8]>,
    pub public_key: RsaPublicKey,
    pub next_index: i32,
    pub last_timestamp_ms: i64,
}

impl VerifiedChatSession {
    pub fn as_protocol_data(&self) -> ChatSessionData<'_> {
        ChatSessionData {
            session_id: self.session_id,
            expires_at: self.expires_at,
            public_key: &self.public_key_der,
            key_signature: &self.key_signature,
        }
    }

    pub fn is_expired(&self, now_ms: i64) -> bool {
        self.expires_at <= now_ms
    }

    pub fn verify_and_advance(
        &mut self,
        sender: Uuid,
        timestamp_ms: i64,
        salt: i64,
        content: &str,
        last_seen: &[[u8; 256]],
        signature: &[u8; 256],
    ) -> Option<i32> {
        let now = now_millis();
        if self.is_expired(now)
            || timestamp_ms < self.last_timestamp_ms
            || (timestamp_ms - now).abs() > CLOCK_SKEW_MILLIS
        {
            return None;
        }
        let mut body = Sha256::new();
        body.update(salt.to_be_bytes());
        body.update(timestamp_ms.div_euclid(1000).to_be_bytes());
        let bytes = content.as_bytes();
        body.update((bytes.len() as i32).to_be_bytes());
        body.update(bytes);
        body.update((last_seen.len() as i32).to_be_bytes());
        for seen in last_seen {
            body.update(seen);
        }
        let body_digest = body.finalize();

        let index = self.next_index;
        let mut outer = Sha256::new();
        outer.update(1i32.to_be_bytes());
        outer.update(index.to_be_bytes());
        outer.update(sender.as_bytes());
        outer.update(self.session_id.as_bytes());
        outer.update(body_digest);
        let digest = outer.finalize();

        if !verify_pkcs1v15(&self.public_key, SHA256_DIGEST_INFO, &digest, signature) {
            return None;
        }
        self.next_index = self.next_index.saturating_add(1);
        self.last_timestamp_ms = timestamp_ms;
        Some(index)
    }
}

#[derive(Clone, Copy)]
struct TrackedEntry {
    signature: [u8; 256],
    pending: bool,
}

pub struct LastSeenValidator {
    tracked: VecDeque<Option<TrackedEntry>>,
    last_pending: Option<[u8; 256]>,
}

impl Default for LastSeenValidator {
    fn default() -> Self {
        Self {
            tracked: VecDeque::from(vec![None; LAST_SEEN_SIZE]),
            last_pending: None,
        }
    }
}

impl LastSeenValidator {
    pub fn add_pending(&mut self, signature: [u8; 256]) -> bool {
        if self.last_pending == Some(signature) {
            return true;
        }
        if self.tracked.len() >= LAST_SEEN_SIZE + MAX_PENDING_MESSAGES {
            return false;
        }
        self.tracked.push_back(Some(TrackedEntry {
            signature,
            pending: true,
        }));
        self.last_pending = Some(signature);
        true
    }

    pub fn apply_offset(&mut self, offset: i32) -> bool {
        let max_offset = self.tracked.len().saturating_sub(LAST_SEEN_SIZE);
        if offset < 0 || (offset as usize) > max_offset {
            return false;
        }
        self.tracked.drain(..(offset as usize));
        true
    }

    pub fn apply_update(
        &mut self,
        offset: i32,
        bitset: &[u8],
    ) -> Result<Vec<[u8; 256]>, &'static str> {
        if bitset.len() != 3 || (bitset[2] & 0xf0) != 0 {
            return Err("Invalid last-seen acknowledgment bitset");
        }
        if !self.apply_offset(offset) {
            return Err("Chat acknowledgment offset out of bounds");
        }
        let mut last_seen = Vec::new();
        for i in 0..LAST_SEEN_SIZE {
            let acknowledged = (bitset[i / 8] & (1 << (i % 8))) != 0;
            let slot = &mut self.tracked[i];
            if acknowledged {
                let Some(entry) = slot.as_mut() else {
                    return Err("Acknowledged missing chat signature");
                };
                entry.pending = false;
                last_seen.push(entry.signature);
            } else {
                if let Some(entry) = slot.as_ref()
                    && !entry.pending
                {
                    return Err("Dropped previously acknowledged chat signature");
                }
                *slot = None;
            }
        }
        Ok(last_seen)
    }
}

pub struct SignatureCache {
    entries: VecDeque<[u8; 256]>,
}

impl Default for SignatureCache {
    fn default() -> Self {
        Self {
            entries: VecDeque::with_capacity(SIGNATURE_CACHE_SIZE),
        }
    }
}

impl SignatureCache {
    pub fn index_of(&self, signature: &[u8; 256]) -> Option<usize> {
        self.entries.iter().position(|entry| entry == signature)
    }

    pub fn pack_previous(&self, signature: &[u8; 256]) -> PreviousMessage {
        match self.index_of(signature) {
            Some(idx) => PreviousMessage::Indexed(VarInt((idx + 1) as i32)),
            None => PreviousMessage::Full(*signature),
        }
    }

    pub fn pack_delete(&self, signature: &[u8; 256]) -> PackedSignature {
        match self.index_of(signature) {
            Some(idx) => PackedSignature::Indexed(VarInt((idx + 1) as i32)),
            None => PackedSignature::Full(*signature),
        }
    }

    pub fn push(&mut self, last_seen: &[[u8; 256]], own: Option<[u8; 256]>) {
        // Match vanilla MessageSignatureCache order: last_seen[0..] then own at front.
        for sig in own.into_iter().chain(last_seen.iter().rev().copied()) {
            if let Some(pos) = self.index_of(&sig) {
                self.entries.remove(pos);
            }
            self.entries.push_front(sig);
            if self.entries.len() > SIGNATURE_CACHE_SIZE {
                self.entries.pop_back();
            }
        }
    }
}

#[derive(Default)]
pub struct PlayerChatState {
    pub session: Option<VerifiedChatSession>,
    pub validator: LastSeenValidator,
    pub cache: SignatureCache,
    pub completions: Vec<String>,
}

impl PlayerChatState {
    pub fn reset(&mut self) {
        self.session = None;
        self.validator = LastSeenValidator::default();
        self.cache = SignatureCache::default();
    }
}

fn read_bounded_bytes(input: &mut &[u8], max: usize) -> Result<Box<[u8]>, ReadingError> {
    let len = input.get_var_int()?.0;
    if len < 0 || (len as usize) > max {
        return Err(ReadingError::Message(
            "Byte array length out of bounds".into(),
        ));
    }
    input.read_boxed_slice(len as usize)
}

impl Player {
    pub(crate) async fn handle_chat_ack(&self, mut payload: &[u8]) -> Result<(), ReadingError> {
        let offset = payload.get_var_int()?.0;
        if !payload.is_empty() {
            return Err(ReadingError::Message("Trailing bytes in chat_ack".into()));
        }
        let ok = self.chat.lock().await.validator.apply_offset(offset);
        if !ok {
            self.kick(TextComponent::translate(
                "multiplayer.disconnect.chat_validation_failed",
                [],
            ))
            .await;
        }
        Ok(())
    }

    pub(crate) async fn handle_chat_session_update(
        self: &Arc<Self>,
        server: &Server,
        mut payload: &[u8],
    ) -> Result<(), ReadingError> {
        let session_id = payload.get_uuid()?;
        let expires_at = payload.get_i64_be()?;
        let public_key_der = read_bounded_bytes(&mut payload, MAX_PUBLIC_KEY_BYTES)?;
        let key_signature = read_bounded_bytes(&mut payload, MAX_KEY_SIGNATURE_BYTES)?;
        if !payload.is_empty() {
            return Err(ReadingError::Message(
                "Trailing bytes in chat_session_update".into(),
            ));
        }

        let now = now_millis();
        if expires_at <= now || public_key_der.is_empty() || key_signature.is_empty() {
            return Ok(());
        }
        let Ok(public_key) = RsaPublicKey::from_public_key_der(&public_key_der) else {
            return Ok(());
        };
        if public_key.size() < 256 {
            return Ok(());
        }

        // Verify Mojang profile public key signature: SHA1withRSA over (uuid || expires_at || key_der).
        let mojang_keys = server
            .mojang_keys
            .certificate_keys(server.auth_client.as_ref())
            .await;
        if mojang_keys.is_empty() {
            return Ok(());
        }
        let mut hasher = Sha1::new();
        hasher.update(self.gameprofile.id.as_bytes());
        hasher.update(expires_at.to_be_bytes());
        hasher.update(&public_key_der);
        let digest = hasher.finalize();

        let verified = mojang_keys.iter().any(|mojang_key| {
            verify_pkcs1v15(mojang_key, SHA1_DIGEST_INFO, &digest, &key_signature)
        });
        if !verified {
            log::debug!(
                "Rejected unverified chat session key for {}",
                self.gameprofile.name
            );
            return Ok(());
        }

        let session = VerifiedChatSession {
            session_id,
            expires_at,
            public_key_der,
            key_signature,
            public_key,
            next_index: 0,
            last_timestamp_ms: 0,
        };
        {
            let mut state = self.chat.lock().await;
            if state
                .session
                .as_ref()
                .is_some_and(|existing| existing.session_id == session_id)
            {
                return Ok(());
            }
            state.session = Some(session.clone());
        }

        let world = self.world().await;
        let data = session.as_protocol_data();
        world
            .broadcast_packet_all(&CPlayerInfoUpdate::new(
                PlayerAction::INITIALIZE_CHAT,
                &[pumpkin_protocol::client::play::Player {
                    uuid: self.gameprofile.id,
                    actions: &[PlayerAction::InitializeChat(Some(data))],
                }],
            ))
            .await;
        Ok(())
    }

    #[expect(clippy::too_many_arguments)]
    pub(crate) async fn deliver_signed_chat(
        &self,
        sender: Uuid,
        sender_name: &str,
        index: i32,
        signature: [u8; 256],
        plain: &str,
        unsigned_content: Option<TextComponent>,
        timestamp: i64,
        salt: i64,
        last_seen: &[[u8; 256]],
    ) {
        let mut state = self.chat.lock().await;
        let previous: Vec<PreviousMessage> = last_seen
            .iter()
            .map(|sig| state.cache.pack_previous(sig))
            .collect();
        state.cache.push(last_seen, Some(signature));
        if !state.validator.add_pending(signature) {
            drop(state);
            self.kick(TextComponent::translate(
                "multiplayer.disconnect.chat_validation_failed",
                [],
            ))
            .await;
            return;
        }
        let packet = CPlayerChatMessage::new(
            sender,
            index.into(),
            Some(Box::new(signature)),
            plain.to_string(),
            timestamp,
            salt,
            previous.into_boxed_slice(),
            unsigned_content,
            FilterType::PassThrough,
            (CHAT + 1).into(),
            TextComponent::text(sender_name.to_string()),
            None,
        );
        // Hold chat lock across enqueue so cache/validator order matches wire order.
        self.client.enqueue_packet(&packet).await;
    }

    pub async fn delete_chat_message(&self, signature: &[u8; 256]) {
        let state = self.chat.lock().await;
        let packed = state.cache.pack_delete(signature);
        self.client
            .enqueue_packet(&CDeleteChat { signature: packed })
            .await;
    }

    pub async fn send_unsigned_chat(&self, sender_name: &str, message: &str) {
        self.client
            .enqueue_packet(&CDisguisedChatMessage::new(
                &TextComponent::text(message.to_string()),
                (CHAT + 1).into(),
                &TextComponent::text(sender_name.to_string()),
                None,
            ))
            .await;
    }
}
