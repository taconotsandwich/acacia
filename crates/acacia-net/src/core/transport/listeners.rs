use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::core::auth::{AuthResult, RejectReason};
use crate::core::error::NetError;
use crate::core::join_ticket::JoinTicketAuthenticator;

use super::*;

pub const MAX_SERVER_LISTENERS: usize = 8;

/// Configured network endpoint listener for a server or listen-host session.
#[derive(Clone)]
pub struct NetworkListener {
    pub(crate) kind: NetworkListenerKind,
}

#[derive(Clone)]
pub(crate) enum NetworkListenerKind {
    #[cfg(feature = "quic")]
    Quic {
        address: SocketAddr,
        identity: quic::NetworkServerIdentity,
    },
    #[cfg(feature = "websocket")]
    WebSocket {
        address: SocketAddr,
        config: websocket::WebSocketServerConfig,
    },
}

impl NetworkListener {
    /// Create a QUIC listener bound to `address` with `identity`.
    #[cfg(feature = "quic")]
    pub fn quic(address: SocketAddr, identity: quic::NetworkServerIdentity) -> Self {
        Self {
            kind: NetworkListenerKind::Quic { address, identity },
        }
    }

    /// Create a WebSocket listener bound to `address` serving `path` with `security`.
    #[cfg(feature = "websocket")]
    pub fn websocket(
        address: SocketAddr,
        path: impl Into<String>,
        security: websocket::WebSocketServerSecurity,
    ) -> Result<Self, NetError> {
        let config = websocket::WebSocketServerConfig::new(path, security)?;
        Ok(Self {
            kind: NetworkListenerKind::WebSocket { address, config },
        })
    }

    /// Configure the browser `Origin` allowlist for a WebSocket listener.
    #[cfg(feature = "websocket")]
    pub fn with_allowed_origins(self, origins: Vec<String>) -> Result<Self, NetError> {
        match self.kind {
            NetworkListenerKind::WebSocket { address, config } => Ok(Self {
                kind: NetworkListenerKind::WebSocket {
                    address,
                    config: config.with_allowed_origins(origins)?,
                },
            }),
            #[cfg(feature = "quic")]
            NetworkListenerKind::Quic { .. } => Err(NetError::Transport(
                "allowed origins apply only to WebSocket listeners".into(),
            )),
        }
    }

    /// Socket address this listener binds to.
    pub(crate) fn address(&self) -> SocketAddr {
        match &self.kind {
            #[cfg(feature = "quic")]
            NetworkListenerKind::Quic { address, .. } => *address,
            #[cfg(feature = "websocket")]
            NetworkListenerKind::WebSocket { address, .. } => *address,
        }
    }
}

#[derive(Clone)]
pub struct NetworkServerOptions {
    listeners: Vec<NetworkListener>,
    authenticator: Arc<dyn AuthHandler>,
}

impl NetworkServerOptions {
    pub fn new(listeners: Vec<NetworkListener>, authenticator: JoinTicketAuthenticator) -> Result<Self, NetError> {
        Self::with_auth(listeners, Arc::new(authenticator)).map_err(|error| NetError::Transport(error.to_string()))
    }

    pub(crate) fn with_auth(
        listeners: Vec<NetworkListener>,
        authenticator: Arc<dyn AuthHandler>,
    ) -> Result<Self, TransportError> {
        if listeners.is_empty() || listeners.len() > MAX_SERVER_LISTENERS {
            return Err(TransportError::Backend("a server requires 1 to 8 listeners".into()));
        }
        Ok(Self {
            listeners,
            authenticator,
        })
    }

    pub(crate) fn primary_address(&self) -> SocketAddr {
        self.listeners[0].address()
    }

    pub(crate) fn open(&self) -> Result<ListenerTransport, TransportError> {
        let admission = Arc::new(ListenerAdmission {
            active: AtomicBool::new(false),
            authenticator: self.authenticator.clone(),
        });
        let mut transports = Vec::with_capacity(self.listeners.len());
        for listener in &self.listeners {
            let (address, config) = match &listener.kind {
                #[cfg(feature = "quic")]
                NetworkListenerKind::Quic { address, identity } => (
                    *address,
                    TransportConfig::quic_server_with_auth(identity.clone(), admission.clone()),
                ),
                #[cfg(feature = "websocket")]
                NetworkListenerKind::WebSocket { address, config } => (
                    *address,
                    TransportConfig::websocket_internal(config.clone(), admission.clone()),
                ),
            };
            // A failed bind drops every endpoint already opened in this batch.
            let mut factory = EndpointFactory::new(Some(config.into()), None);
            transports.push(factory.open(EndpointMode::Server, address)?);
        }
        admission.active.store(true, Ordering::Release);
        Ok(ListenerTransport {
            transports,
            routes: HashMap::new(),
            retired: Vec::new(),
        })
    }
}

struct ListenerAdmission {
    active: AtomicBool,
    authenticator: Arc<dyn AuthHandler>,
}

impl AuthHandler for ListenerAdmission {
    fn authorize(&self, address: SocketAddr, token: &[u8]) -> AuthResult {
        if !self.active.load(Ordering::Acquire) {
            return AuthResult::Reject(RejectReason::new("server listeners are not ready"));
        }
        self.authenticator.authorize(address, token)
    }
}

pub(crate) struct ListenerTransport {
    transports: Vec<ActiveTransport>,
    routes: HashMap<u64, usize>,
    retired: Vec<u64>,
}

impl ListenerTransport {
    pub(crate) fn poll(&mut self, context: &mut TransportContext<u64>) {
        for conn in self.retired.drain(..) {
            self.routes.remove(&conn);
        }
        let timeout = context.timeout / self.transports.len() as u32;
        for (index, transport) in self.transports.iter_mut().enumerate() {
            let start = context.events.len();
            transport.poll(&mut TransportContext::new(context.events, timeout));
            for event in &context.events[start..] {
                match event {
                    TransportEvent::Connected { conn, .. } => {
                        self.routes.insert(*conn, index);
                    }
                    TransportEvent::Disconnected { conn, .. } => self.retired.push(*conn),
                    TransportEvent::Received { .. } => {}
                }
            }
        }
    }

    pub(crate) fn send(&mut self, conn: u64, channel: ChannelKind, payload: Bytes) -> Result<(), TransportError> {
        let transport = self
            .routes
            .get(&conn)
            .ok_or_else(|| TransportError::UnknownConnection(conn.to_string()))?;
        self.transports[*transport].send(conn, channel, payload)
    }

    pub(crate) fn disconnect(&mut self, conn: u64) {
        if let Some(index) = self.routes.get(&conn) {
            self.transports[*index].disconnect(conn);
        }
    }

    pub(crate) fn take_client_data(&mut self, conn: u64) -> Option<ClientData> {
        self.transports[*self.routes.get(&conn)?].take_client_data(conn)
    }
}

#[cfg(test)]
#[path = "../../tests/core/transport/listeners/mod.rs"]
mod tests;
