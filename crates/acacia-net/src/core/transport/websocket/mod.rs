mod config;
mod driver;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use tokio::runtime::Runtime;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};

use super::auth::process_auth_verifier_pool;
use super::budget::{ByteBudget, ByteReservation};
use super::endpoint::{NetworkEndpoint, NetworkTransportKind};
use super::{Transport, TransportContext, TransportError, TransportEvent};
use crate::core::auth::{AuthHandler, ClientData};
use crate::core::channel::ChannelKind;
use crate::core::limits::MAX_TRANSPORT_FRAME_BYTES;

use config::WebSocketSecurityKind;
pub(crate) use config::WebSocketServerConfig;
pub use config::WebSocketServerSecurity;

pub(crate) const MAX_PEERS: usize = 128;
const MAX_PENDING_HANDSHAKES: usize = 32;
const INBOUND_QUEUE_CAPACITY: usize = 1024;
const INBOUND_BYTE_BUDGET: usize = 64 * 1024 * 1024;
const AUTH_TIMEOUT: Duration = Duration::from_secs(5);

struct SendCommand {
    payload: Bytes,
    _reservation: ByteReservation,
}

struct Peer {
    sender: flume::Sender<SendCommand>,
    budget: Arc<ByteBudget>,
    shutdown: watch::Sender<bool>,
    client_data: Option<ClientData>,
}

impl Drop for Peer {
    fn drop(&mut self) {
        self.shutdown.send_replace(true);
    }
}

struct Inbound {
    event: TransportEvent<u64>,
    accepted: Option<Peer>,
    _bytes: Option<ByteReservation>,
    _connection: Option<OwnedSemaphorePermit>,
}

pub struct WebSocketTransport {
    local_addr: SocketAddr,
    endpoint: NetworkEndpoint,
    runtime: Option<Runtime>,
    shutdown: watch::Sender<bool>,
    inbound: flume::Receiver<Inbound>,
    peers: HashMap<u64, Peer>,
    retired: Vec<u64>,
}

impl WebSocketTransport {
    pub(crate) fn listen(
        addr: SocketAddr,
        config: WebSocketServerConfig,
        authenticator: Arc<dyn AuthHandler>,
    ) -> Result<Self, TransportError> {
        Self::listen_with_byte_budget(addr, config, authenticator, INBOUND_BYTE_BUDGET)
    }

    pub(super) fn listen_with_byte_budget(
        addr: SocketAddr,
        config: WebSocketServerConfig,
        authenticator: Arc<dyn AuthHandler>,
        inbound_byte_budget: usize,
    ) -> Result<Self, TransportError> {
        if config.security.is_local_development() && !addr.ip().is_loopback() {
            return Err(TransportError::Backend(
                "unencrypted development WebSocket listeners require a loopback address".into(),
            ));
        }
        let verifier = process_auth_verifier_pool().map_err(TransportError::Backend)?;
        let listener = std::net::TcpListener::bind(addr).map_err(io_error)?;
        listener.set_nonblocking(true).map_err(io_error)?;
        let local_addr = listener.local_addr().map_err(io_error)?;
        let endpoint = NetworkEndpoint::bound(
            NetworkTransportKind::WebSocket,
            local_addr,
            config.path.clone(),
            config.security.terminates_tls(),
        );
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(io_error)?;
        let listener = {
            let _entered = runtime.enter();
            tokio::net::TcpListener::from_std(listener).map_err(io_error)?
        };
        let (sender, inbound) = flume::bounded(INBOUND_QUEUE_CAPACITY);
        let (shutdown, stopped) = watch::channel(false);
        runtime.spawn(driver::accept_loop(
            listener,
            Arc::new(config),
            authenticator,
            verifier,
            sender,
            ByteBudget::new(inbound_byte_budget),
            stopped,
        ));
        Ok(Self {
            local_addr,
            endpoint,
            runtime: Some(runtime),
            shutdown,
            inbound,
            peers: HashMap::new(),
            retired: Vec::new(),
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub(crate) fn endpoint(&self) -> &NetworkEndpoint {
        &self.endpoint
    }

    pub(crate) fn take_client_data(&mut self, conn: u64) -> Option<ClientData> {
        self.peers.get_mut(&conn)?.client_data.take()
    }

    fn publish(&mut self, inbound: Inbound, ctx: &mut TransportContext<u64>) {
        if let TransportEvent::Connected { conn, .. } = &inbound.event {
            self.peers
                .insert(*conn, inbound.accepted.expect("accepted WebSocket sender"));
        } else if let TransportEvent::Disconnected { conn, .. } = &inbound.event {
            // The runtime consumes authentication data after polling the whole
            // batch, including a peer that connected and closed in that batch.
            self.retired.push(*conn);
        }
        ctx.push(inbound.event);
    }
}

impl Transport for WebSocketTransport {
    type ConnectionId = u64;

    fn poll(&mut self, ctx: &mut TransportContext<u64>) {
        for conn in self.retired.drain(..) {
            self.peers.remove(&conn);
        }
        if let Ok(event) = self.inbound.recv_timeout(ctx.timeout()) {
            self.publish(event, ctx);
        }
        for _ in 1..INBOUND_QUEUE_CAPACITY {
            let Ok(event) = self.inbound.try_recv() else {
                break;
            };
            self.publish(event, ctx);
        }
    }

    fn send(&mut self, conn: u64, channel: ChannelKind, payload: Bytes) -> Result<(), TransportError> {
        if channel != ChannelKind::ReliableOrdered {
            return Err(TransportError::Backend(
                "WebSocket requires reliable ordered channels".into(),
            ));
        }
        if payload.len() > MAX_TRANSPORT_FRAME_BYTES {
            return Err(TransportError::Backend(
                "WebSocket frame exceeds transport limit".into(),
            ));
        }
        let peer = self
            .peers
            .get(&conn)
            .ok_or_else(|| TransportError::UnknownConnection(conn.to_string()))?;
        let reservation = peer
            .budget
            .try_reserve(payload.len())
            .ok_or(TransportError::Backpressure)?;
        peer.sender
            .try_send(SendCommand {
                payload,
                _reservation: reservation,
            })
            .map_err(|error| match error {
                flume::TrySendError::Full(_) => TransportError::Backpressure,
                flume::TrySendError::Disconnected(_) => TransportError::Closed,
            })
    }

    fn disconnect(&mut self, conn: u64) {
        if let Some(peer) = self.peers.get(&conn) {
            peer.shutdown.send_replace(true);
        }
    }

    fn connect(&mut self, _addr: SocketAddr) -> Result<u64, TransportError> {
        Err(TransportError::Backend(
            "WebSocket listener cannot initiate a connection".into(),
        ))
    }
}

impl Drop for WebSocketTransport {
    fn drop(&mut self) {
        self.shutdown.send_replace(true);
        self.peers.clear();
        if let Some(runtime) = self.runtime.take() {
            super::budget::shutdown_runtime_until(runtime, std::time::Instant::now() + Duration::from_millis(500));
        }
    }
}

fn io_error(error: std::io::Error) -> TransportError {
    TransportError::Backend(error.to_string())
}

#[cfg(test)]
#[path = "../../../tests/core/transport/websocket/mod.rs"]
mod tests;
