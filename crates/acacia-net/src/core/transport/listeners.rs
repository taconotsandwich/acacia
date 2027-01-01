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
        /// Without one the listener does not open.
        identity: Option<quic::NetworkServerIdentity>,
    },
    #[cfg(feature = "websocket")]
    WebSocket {
        address: SocketAddr,
        config: websocket::WebSocketServerConfig,
    },
}

impl NetworkListener {
    /// A QUIC listener on the IP address `host`, which presents `identity`.
    /// Port 0 takes a free port.
    #[cfg(feature = "quic")]
    pub fn quic(host: &str, port: u16, identity: quic::NetworkServerIdentity) -> Result<Self, NetError> {
        Ok(Self::quic_at(endpoint::bind_address(host, port)?, identity))
    }

    #[cfg(feature = "quic")]
    pub(crate) fn quic_at(address: SocketAddr, identity: quic::NetworkServerIdentity) -> Self {
        Self {
            kind: NetworkListenerKind::Quic {
                address,
                identity: Some(identity),
            },
        }
    }

    /// A QUIC listener that [`NetworkServerOptions::with_quic_identity`] has
    /// to complete before a start.
    #[cfg(feature = "quic")]
    pub(crate) fn quic_without_identity(address: SocketAddr) -> Self {
        Self {
            kind: NetworkListenerKind::Quic {
                address,
                identity: None,
            },
        }
    }

    /// A WebSocket listener on the IP address `host`, serving `path` with
    /// `security`. Port 0 takes a free port.
    #[cfg(feature = "websocket")]
    pub fn websocket(
        host: &str,
        port: u16,
        path: &str,
        security: websocket::WebSocketServerSecurity,
    ) -> Result<Self, NetError> {
        Self::websocket_at(endpoint::bind_address(host, port)?, path, security)
    }

    #[cfg(feature = "websocket")]
    pub(crate) fn websocket_at(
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
    /// The certificate of the QUIC listeners when `net.quic.identity=dev`
    /// generated their identity.
    #[cfg(feature = "quic")]
    pub(crate) development_certificate: Option<Vec<u8>>,
}

impl NetworkServerOptions {
    /// Serve 1 to 8 `listeners`, which admit the clients `authenticator`
    /// accepts.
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
            #[cfg(feature = "quic")]
            development_certificate: None,
        })
    }

    /// Give every QUIC listener `identity`, in place of the one it has.
    #[cfg(feature = "quic")]
    pub fn with_quic_identity(mut self, identity: quic::NetworkServerIdentity) -> Self {
        self.development_certificate = None;
        for listener in &mut self.listeners {
            match &mut listener.kind {
                NetworkListenerKind::Quic { identity: current, .. } => *current = Some(identity.clone()),
                #[cfg(feature = "websocket")]
                NetworkListenerKind::WebSocket { .. } => {}
            }
        }
        self
    }

    /// Give every WebSocket listener `security`, in place of the one it has.
    #[cfg(feature = "websocket")]
    pub fn with_websocket_security(mut self, security: websocket::WebSocketServerSecurity) -> Self {
        for listener in &mut self.listeners {
            match &mut listener.kind {
                NetworkListenerKind::WebSocket { config, .. } => config.set_security(security.clone()),
                #[cfg(feature = "quic")]
                NetworkListenerKind::Quic { .. } => {}
            }
        }
        self
    }

    /// Give every WebSocket listener the browser `Origin` allowlist `origins`.
    #[cfg(feature = "websocket")]
    pub(crate) fn with_websocket_origins(mut self, origins: &[String]) -> Result<Self, NetError> {
        for listener in &mut self.listeners {
            match &mut listener.kind {
                NetworkListenerKind::WebSocket { config, .. } => {
                    *config = config.clone().with_allowed_origins(origins.to_vec())?;
                }
                #[cfg(feature = "quic")]
                NetworkListenerKind::Quic { .. } => {}
            }
        }
        Ok(self)
    }

    #[cfg(feature = "quic")]
    pub(crate) fn has_quic_listener(&self) -> bool {
        self.listeners
            .iter()
            .any(|listener| matches!(listener.kind, NetworkListenerKind::Quic { .. }))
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
                NetworkListenerKind::Quic { address, identity } => {
                    let identity = identity.clone().ok_or_else(|| {
                        TransportError::Backend(
                            "a QUIC listener has no server identity: set the launch key `net.quic.identity` or call \
                             `NetworkServerOptions::with_quic_identity`"
                                .into(),
                        )
                    })?;
                    (
                        *address,
                        TransportConfig::quic_server_with_auth(identity, admission.clone()),
                    )
                }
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
            #[cfg(feature = "quic")]
            development_certificate: self.development_certificate.clone(),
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
    #[cfg(feature = "quic")]
    development_certificate: Option<Vec<u8>>,
}

impl ListenerTransport {
    pub(crate) fn bound(&self) -> Result<BoundListeners, TransportError> {
        let mut endpoints = Vec::with_capacity(self.transports.len());
        for transport in &self.transports {
            endpoints.extend(transport.bound()?.endpoints);
        }
        Ok(BoundListeners {
            endpoints,
            #[cfg(feature = "quic")]
            development_certificate: self.development_certificate.clone(),
        })
    }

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
