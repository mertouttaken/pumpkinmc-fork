use std::net::SocketAddr;

use packet::{ClientboundPacket, Packet, PacketError, ServerboundPacket};
use pumpkin_config::{RCONConfig, advanced_config};
use std::sync::Arc;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    select,
};

use crate::{SHOULD_STOP, STOP_INTERRUPT, server::Server};

mod packet;

pub struct RCONServer;

impl RCONServer {
    pub async fn run(config: &RCONConfig, server: Arc<Server>) -> Result<(), std::io::Error> {
        let listener = tokio::net::TcpListener::bind(config.address).await?;

        let password = Arc::new(config.password.clone());

        let connections = (config.max_connections != 0).then(|| {
            Arc::new(tokio::sync::Semaphore::new(
                (config.max_connections as usize).min(tokio::sync::Semaphore::MAX_PERMITS),
            ))
        });
        while !SHOULD_STOP.load(std::sync::atomic::Ordering::Relaxed) {
            let await_new_client = || async {
                let t1 = listener.accept();
                let t2 = STOP_INTERRUPT.notified();

                select! {
                    client = t1 => Some(client),
                    () = t2 => None,
                }
            };
            // Asynchronously wait for an inbound socket.

            let Some(result) = await_new_client().await else {
                break;
            };
            let (connection, address) = result?;

            let permit = match &connections {
                Some(limit) => match limit.clone().try_acquire_owned() {
                    Ok(permit) => Some(permit),
                    Err(_) => continue,
                },
                None => None,
            };
            let mut client = RCONClient::new(connection, address);

            let password = password.clone();
            let server = server.clone();
            tokio::spawn(async move {
                let _permit = permit;
                while !client.handle(&server, &password).await {}
                log::debug!("closed RCON connection");
            });
        }
        Ok(())
    }
}

pub struct RCONClient {
    connection: tokio::net::TcpStream,
    address: SocketAddr,
    logged_in: bool,
    incoming: Vec<u8>,
    closed: bool,
}

impl RCONClient {
    #[must_use]
    pub const fn new(connection: tokio::net::TcpStream, address: SocketAddr) -> Self {
        Self {
            connection,
            address,
            logged_in: false,
            incoming: Vec::new(),
            closed: false,
        }
    }

    /// Returns whether the client is closed or not.
    pub async fn handle(&mut self, server: &Arc<Server>, password: &str) -> bool {
        if !self.closed {
            match self.read_bytes().await {
                // The stream is closed, so we can't reply, so we just close everything.
                Ok(true) => return true,
                Ok(false) => {}
                Err(e) => {
                    log::error!("Could not read packet: {e}");
                    return true;
                }
            }
            // If we get a close here, we might have a reply, which we still want to write.
            while !self.closed {
                match self.receive_packet().await {
                    Ok(Some(packet)) => {
                        if let Err(e) = self.poll(server, password, packet).await {
                            log::error!("RCON error: {e}");
                            self.closed = true;
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        log::error!("RCON error: {e}");
                        self.closed = true;
                    }
                }
            }
        }
        self.closed
    }

    async fn poll(
        &mut self,
        server: &Arc<Server>,
        password: &str,
        packet: Packet,
    ) -> Result<(), PacketError> {
        let config = &advanced_config().networking.rcon;
        match packet.get_type() {
            ServerboundPacket::Auth => {
                if packet.get_body() == password {
                    self.send(ClientboundPacket::AuthResponse, packet.get_id(), "")
                        .await?;
                    if config.logging.logged_successfully {
                        log::info!("RCON ({}): Client logged in successfully", self.address);
                    }
                    self.logged_in = true;
                } else {
                    if config.logging.wrong_password {
                        log::info!("RCON ({}): Client tried the wrong password", self.address);
                    }
                    self.send(ClientboundPacket::AuthResponse, -1, "").await?;
                    self.closed = true;
                }
            }
            ServerboundPacket::ExecCommand => {
                if self.logged_in {
                    let output = Arc::new(tokio::sync::Mutex::new(Vec::<String>::new()));

                    let _gate = server.checkpoint_gate.read().await;
                    let mut sender = crate::command::CommandSender::Rcon(output.clone());
                    if let Some(cmd) = crate::command::dispatcher::CommandDispatcher::prepare(
                        &sender,
                        packet.get_body().to_owned(),
                    )
                    .await
                    {
                        crate::command::dispatcher::CommandDispatcher::run_prepared(
                            &mut sender,
                            server,
                            cmd,
                        )
                        .await;
                    }
                    // Release checkpoint_gate before socket writes so a stalled RCON peer cannot block checkpoints.
                    drop(_gate);
                    let lines = std::mem::take(&mut *output.lock().await);
                    if lines.is_empty() {
                        self.send(ClientboundPacket::Output, packet.get_id(), "")
                            .await?;
                    }
                    for line in &lines {
                        if config.logging.commands {
                            log::info!("RCON ({}): {}", self.address, line);
                        }
                        self.send(ClientboundPacket::Output, packet.get_id(), line)
                            .await?;
                    }
                }
            }
        }
        Ok(())
    }

    async fn read_bytes(&mut self) -> std::io::Result<bool> {
        let mut buf = [0; 1460];
        let n = self.connection.read(&mut buf).await?;
        if n == 0 {
            return Ok(true);
        }
        self.incoming.extend_from_slice(&buf[..n]);
        Ok(false)
    }

    async fn send(
        &mut self,
        packet: ClientboundPacket,
        id: i32,
        body: &str,
    ) -> Result<(), PacketError> {
        let buf = packet.write_buf(id, body);
        self.connection
            .write_all(&buf)
            .await
            .map_err(PacketError::FailedSend)?;
        Ok(())
    }

    async fn receive_packet(&mut self) -> Result<Option<Packet>, PacketError> {
        Packet::deserialize(&mut self.incoming).await
    }
}
