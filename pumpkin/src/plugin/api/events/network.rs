//! Play-stage hooks. Payload excludes the packet ID, compression and framing.
use crate::plugin::emit;
use bytes::Bytes;
use pumpkin_macros::{Event, cancellable};
use pumpkin_protocol::{RawPacket, ser::NetworkReadExt};
use std::sync::{
    LazyLock,
    atomic::{AtomicBool, Ordering},
};
static RX: AtomicBool = AtomicBool::new(false);
static TX: AtomicBool = AtomicBool::new(false);
pub(crate) fn enable(name: &str) {
    match name {
        "PacketReceiveEvent" => RX.store(true, Ordering::Release),
        "PacketSendEvent" => TX.store(true, Ordering::Release),
        _ => {}
    }
}
static NAMES: LazyLock<serde_json::Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../../assets/packets.json"))
        .expect("protocol registry")
});
fn name(dir: &str, id: i32) -> &'static str {
    NAMES[dir]["play"][id as usize]
        .as_str()
        .unwrap_or("unknown")
}
#[cancellable]
#[derive(Event, Clone)]
pub struct PacketReceiveEvent {
    pub client_id: usize,
    pub player_id: uuid::Uuid,
    pub packet_id: i32,
    pub name: &'static str,
    pub payload: Bytes,
}
#[cancellable]
#[derive(Event, Clone)]
pub struct PacketSendEvent {
    pub client_id: usize,
    pub packet_id: i32,
    pub name: &'static str,
    pub payload: Bytes,
}
tokio::task_local! {static IN_PACKET:();}
pub(crate) async fn receive(player: &crate::entity::player::Player, packet: &RawPacket) -> bool {
    if !RX.load(Ordering::Acquire) || IN_PACKET.try_with(|_| ()).is_ok() {
        return true;
    }
    !IN_PACKET
        .scope(
            (),
            emit(PacketReceiveEvent {
                client_id: player.client.id,
                player_id: player.gameprofile.id,
                packet_id: packet.id,
                name: name("serverbound", packet.id),
                payload: packet.payload.clone(),
                cancelled: false,
            }),
        )
        .await
        .cancelled
}
pub(crate) async fn send(client: &crate::net::Client, bytes: &Bytes) -> bool {
    if !TX.load(Ordering::Acquire)
        || client.connection_state.load() != pumpkin_protocol::ConnectionState::Play
        || IN_PACKET.try_with(|_| ()).is_ok()
    {
        return true;
    }
    let mut reader = &bytes[..];
    let Ok(id) = reader.get_var_int() else {
        return false;
    };
    !IN_PACKET
        .scope(
            (),
            emit(PacketSendEvent {
                client_id: client.id,
                packet_id: id.0,
                name: name("clientbound", id.0),
                payload: bytes.slice(bytes.len() - reader.len()..),
                cancelled: false,
            }),
        )
        .await
        .cancelled
}
