//! Transport trait and concrete implementations.
//!
//! Two transports ship, isolated behind the trait:
//! - `quic::QuicTransport` -- default. Real `quinn` 0.11.
//! - `loopback::LoopbackTransport` -- in-memory, for tests.
//!
//! `poll` is called by the network thread's run loop. The transport reports
//! `Connected`, `Disconnected`, and `Received` events through
//! `TransportContext`. Reliability and ordering live above the trait so
//! transports without native support can be wrapped.

use std::fmt::Debug;
use std::hash::Hash;
use std::net::SocketAddr;
use std::time::Duration;

#[cfg(any(feature = "quic", feature = "websocket"))]
fn next_connection_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |value| value.checked_add(1))
        .expect("transport connection identity space exhausted")
}

use bytes::Bytes;
use thiserror::Error;

#[cfg(feature = "quic")]
use crate::core::auth::NetworkCredentials;
use crate::core::auth::{AuthHandler, ClientData};
use crate::core::channel::ChannelKind;
use crate::core::error::DisconnectReason;

use endpoint::BoundListeners;
#[cfg(feature = "quic")]
use endpoint::{NetworkEndpoint, NetworkTransportKind};

#[cfg(any(feature = "quic", feature = "websocket"))]
mod auth;
#[cfg(any(feature = "quic", feature = "websocket"))]
mod budget;
#[cfg(feature = "quic")]
pub mod client;
pub mod endpoint;
#[cfg(any(feature = "quic", feature = "websocket"))]
pub mod listeners;
pub mod loopback;
#[cfg(feature = "quic")]
pub mod quic;
#[cfg(feature = "websocket")]
pub mod websocket;

/// Errors a `Transport` can emit on a send call.
#[derive(Debug, Error)]
pub enum TransportError {
    #[error("connection {0:?} not found")]
    UnknownConnection(String),
    #[error("transport queue full")]
    Backpressure,
    #[error("transport closed")]
    Closed,
    #[error("transport backend: {0}")]
    Backend(String),
}

/// Events the transport drives upward via `TransportContext`.
#[derive(Debug)]
pub enum TransportEvent<C> {
    Connected {
        conn: C,
        addr: SocketAddr,
    },
    Disconnected {
        conn: C,
        reason: DisconnectReason,
    },
    Received {
        conn: C,
        channel: ChannelKind,
        bytes: Bytes,
    },
}

/// Sink the transport drives during `poll`.
pub struct TransportContext<'a, C> {
    pub(crate) events: &'a mut Vec<TransportEvent<C>>,
    pub(crate) timeout: Duration,
}

impl<'a, C> TransportContext<'a, C> {
    pub fn new(events: &'a mut Vec<TransportEvent<C>>, timeout: Duration) -> Self {
        Self { events, timeout }
    }

    pub fn push(&mut self, ev: TransportEvent<C>) {
        self.events.push(ev);
    }

    pub fn timeout(&self) -> Duration {
        self.timeout
    }
}

/// Wire-level transport. Implementations live in `loopback` and `quic`.
pub trait Transport: Send + 'static {
    type ConnectionId: Copy + Eq + Hash + Send + Sync + Debug + 'static;

    /// Drive the transport one tick. The transport pushes any
    /// connected/disconnected/received events into `ctx` and otherwise
    /// progresses internal I/O.
    fn poll(&mut self, ctx: &mut TransportContext<Self::ConnectionId>);

    fn send(&mut self, conn: Self::ConnectionId, channel: ChannelKind, payload: Bytes) -> Result<(), TransportError>;

    fn disconnect(&mut self, conn: Self::ConnectionId);

    /// Initiate an outbound connection. The semantics of `addr` is
    /// transport-defined (TCP/UDP address for QUIC; fabric address for
    /// loopback).
    fn connect(&mut self, addr: SocketAddr) -> Result<Self::ConnectionId, TransportError>;
}

/// Restartable endpoint configuration for a
/// [`crate::core::net::NetSession`].
pub struct TransportConfig {
    pub(crate) kind: TransportConfigKind,
}

pub(crate) enum TransportConfigKind {
    #[cfg(any(feature = "quic", feature = "websocket"))]
    Listeners(listeners::NetworkServerOptions),
    #[cfg(feature = "websocket")]
    WebSocket {
        config: websocket::WebSocketServerConfig,
        authenticator: std::sync::Arc<dyn AuthHandler>,
    },
    /// Native QUIC with explicit server identity and/or verified client
    /// trust policy.
    #[cfg(feature = "quic")]
    Quic(quic::QuicEndpointConfig),
    /// In-memory endpoint configuration used by deterministic tests.
    Loopback {
        fabric: loopback::LoopbackFabric,
        local: SocketAddr,
    },
    /// Restartable in-memory endpoint with deterministic send-side faults.
    FaultyLoopback {
        fabric: loopback::LoopbackFabric,
        local: SocketAddr,
        faults: loopback::LoopbackFaults,
    },
}

impl TransportConfig {
    #[cfg(any(feature = "quic", feature = "websocket"))]
    pub fn listeners(options: listeners::NetworkServerOptions) -> Self {
        Self {
            kind: TransportConfigKind::Listeners(options),
        }
    }

    #[cfg(feature = "quic")]
    pub fn quic(config: quic::QuicEndpointConfig) -> Self {
        Self {
            kind: TransportConfigKind::Quic(config),
        }
    }

    /// Dedicated-server QUIC configuration with mandatory application
    /// authentication.
    #[cfg(feature = "quic")]
    pub fn quic_server_authenticated(
        identity: quic::NetworkServerIdentity,
        authenticator: crate::core::join_ticket::JoinTicketAuthenticator,
    ) -> Self {
        Self::quic_server_with_auth(identity, std::sync::Arc::new(authenticator))
    }

    /// Verified QUIC client configuration with an explicit ACJT credential.
    #[cfg(feature = "quic")]
    pub fn quic_client_authenticated(trust: quic::QuicClientTrust, credentials: NetworkCredentials) -> Self {
        Self {
            kind: TransportConfigKind::Quic(quic::QuicEndpointConfig::client_authenticated(trust, credentials)),
        }
    }

    #[cfg(feature = "quic")]
    pub(crate) fn quic_server_with_auth(
        identity: quic::NetworkServerIdentity,
        authenticator: std::sync::Arc<dyn AuthHandler>,
    ) -> Self {
        Self {
            kind: TransportConfigKind::Quic(quic::QuicEndpointConfig::server_with_auth(identity, authenticator)),
        }
    }

    #[cfg(feature = "websocket")]
    pub(crate) fn websocket_internal(
        config: websocket::WebSocketServerConfig,
        authenticator: std::sync::Arc<dyn AuthHandler>,
    ) -> Self {
        Self {
            kind: TransportConfigKind::WebSocket { config, authenticator },
        }
    }

    pub(crate) fn loopback(fabric: loopback::LoopbackFabric, local: SocketAddr) -> Self {
        Self {
            kind: TransportConfigKind::Loopback { fabric, local },
        }
    }

    pub(crate) fn faulty_loopback(
        fabric: loopback::LoopbackFabric,
        local: SocketAddr,
        faults: loopback::LoopbackFaults,
    ) -> Self {
        Self {
            kind: TransportConfigKind::FaultyLoopback { fabric, local, faults },
        }
    }
}

/// Selecting a transport does not open a socket or register a loopback
/// endpoint. Endpoint construction is deferred until the session receives a
/// start command.
pub enum TransportChoice {
    /// Any opaque [`TransportConfig`].
    Config(TransportConfig),
    #[cfg(any(feature = "quic", feature = "websocket"))]
    Listeners(listeners::NetworkServerOptions),
    /// Native QUIC with explicit identity, trust, and application credentials.
    #[cfg(feature = "quic")]
    Quic(quic::QuicEndpointConfig),
    /// In-memory transport configuration. The endpoint is registered only
    /// when the session starts.
    Loopback {
        fabric: loopback::LoopbackFabric,
        local: SocketAddr,
    },
    /// Restartable deterministic fault endpoint.
    FaultyLoopback {
        fabric: loopback::LoopbackFabric,
        local: SocketAddr,
        faults: loopback::LoopbackFaults,
    },
}

impl TransportChoice {
    pub(crate) fn into_config(self) -> TransportConfig {
        match self {
            Self::Config(config) => config,
            #[cfg(any(feature = "quic", feature = "websocket"))]
            Self::Listeners(listeners) => TransportConfig::listeners(listeners),
            #[cfg(feature = "quic")]
            Self::Quic(config) => TransportConfig::quic(config),
            Self::Loopback { fabric, local } => TransportConfig::loopback(fabric, local),
            Self::FaultyLoopback { fabric, local, faults } => TransportConfig::faulty_loopback(fabric, local, faults),
        }
    }
}

impl From<TransportConfig> for TransportChoice {
    fn from(config: TransportConfig) -> Self {
        Self::Config(config)
    }
}

/// Whether a newly-created endpoint accepts peers or initiates a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EndpointMode {
    Client,
    Server,
}

/// Type-erased transport set used by the runtime. All native transports use
/// opaque `u64` connection identifiers, so erasure does not add a lookup or
/// allocation to send/poll operations.
pub(crate) enum ActiveTransport {
    #[cfg(any(feature = "quic", feature = "websocket"))]
    Listeners(listeners::ListenerTransport),
    #[cfg(feature = "websocket")]
    WebSocket(websocket::WebSocketTransport),
    #[cfg(feature = "quic")]
    Quic(quic::QuicTransport),
    Loopback(loopback::LoopbackTransport),
    FaultyLoopback(loopback::FaultyLoopbackTransport),
}

impl ActiveTransport {
    /// What a server transport listens on. A loopback endpoint is reachable
    /// only through its fabric, so it has no
    /// [`NetworkEndpoint`](endpoint::NetworkEndpoint).
    pub(crate) fn bound(&self) -> Result<BoundListeners, TransportError> {
        let endpoints = match self {
            #[cfg(any(feature = "quic", feature = "websocket"))]
            Self::Listeners(transport) => return transport.bound(),
            #[cfg(feature = "websocket")]
            Self::WebSocket(transport) => vec![transport.endpoint().clone()],
            #[cfg(feature = "quic")]
            Self::Quic(transport) => vec![NetworkEndpoint::bound(
                NetworkTransportKind::Quic,
                transport.local_addr()?,
                String::new(),
                true,
            )],
            Self::Loopback(_) | Self::FaultyLoopback(_) => Vec::new(),
        };
        Ok(BoundListeners {
            endpoints,
            #[cfg(feature = "quic")]
            development_certificate: None,
        })
    }

    pub(crate) fn poll(&mut self, ctx: &mut TransportContext<u64>) {
        match self {
            #[cfg(any(feature = "quic", feature = "websocket"))]
            Self::Listeners(transport) => transport.poll(ctx),
            #[cfg(feature = "websocket")]
            Self::WebSocket(transport) => transport.poll(ctx),
            #[cfg(feature = "quic")]
            Self::Quic(transport) => transport.poll(ctx),
            Self::Loopback(transport) => transport.poll(ctx),
            Self::FaultyLoopback(transport) => transport.poll(ctx),
        }
    }

    pub(crate) fn send(&mut self, conn: u64, channel: ChannelKind, payload: Bytes) -> Result<(), TransportError> {
        match self {
            #[cfg(any(feature = "quic", feature = "websocket"))]
            Self::Listeners(transport) => transport.send(conn, channel, payload),
            #[cfg(feature = "websocket")]
            Self::WebSocket(transport) => transport.send(conn, channel, payload),
            #[cfg(feature = "quic")]
            Self::Quic(transport) => transport.send(conn, channel, payload),
            Self::Loopback(transport) => transport.send(conn, channel, payload),
            Self::FaultyLoopback(transport) => transport.send(conn, channel, payload),
        }
    }

    pub(crate) fn disconnect(&mut self, conn: u64) {
        match self {
            #[cfg(any(feature = "quic", feature = "websocket"))]
            Self::Listeners(transport) => transport.disconnect(conn),
            #[cfg(feature = "websocket")]
            Self::WebSocket(transport) => transport.disconnect(conn),
            #[cfg(feature = "quic")]
            Self::Quic(transport) => transport.disconnect(conn),
            Self::Loopback(transport) => transport.disconnect(conn),
            Self::FaultyLoopback(transport) => transport.disconnect(conn),
        }
    }

    pub(crate) fn connect(&mut self, addr: SocketAddr) -> Result<u64, TransportError> {
        match self {
            #[cfg(any(feature = "quic", feature = "websocket"))]
            Self::Listeners(_) => Err(TransportError::Backend(
                "server listeners cannot initiate connections".into(),
            )),
            #[cfg(feature = "websocket")]
            Self::WebSocket(transport) => transport.connect(addr),
            #[cfg(feature = "quic")]
            Self::Quic(transport) => transport.connect(addr),
            Self::Loopback(transport) => transport.connect(addr),
            Self::FaultyLoopback(transport) => transport.connect(addr),
        }
    }

    pub(crate) fn take_client_data(&mut self, _conn: u64) -> Option<ClientData> {
        match self {
            #[cfg(any(feature = "quic", feature = "websocket"))]
            Self::Listeners(transport) => transport.take_client_data(_conn),
            #[cfg(feature = "websocket")]
            Self::WebSocket(transport) => transport.take_client_data(_conn),
            #[cfg(feature = "quic")]
            Self::Quic(transport) => transport.take_client_data(_conn),
            Self::Loopback(_) | Self::FaultyLoopback(_) => None,
        }
    }
}

/// Restartable endpoint source owned by the network driver.
pub(crate) struct EndpointFactory {
    choice: EndpointChoice,
    #[cfg(feature = "quic")]
    auth: Option<std::sync::Arc<dyn AuthHandler>>,
}

enum EndpointChoice {
    #[cfg(any(feature = "quic", feature = "websocket"))]
    Listeners(listeners::NetworkServerOptions),
    #[cfg(feature = "websocket")]
    WebSocket {
        config: websocket::WebSocketServerConfig,
        authenticator: std::sync::Arc<dyn AuthHandler>,
    },
    #[cfg(feature = "quic")]
    Quic(Box<QuicEndpointChoice>),
    Loopback {
        fabric: loopback::LoopbackFabric,
        local: SocketAddr,
        faults: Option<loopback::LoopbackFaults>,
    },
    Unconfigured,
}

#[cfg(feature = "quic")]
struct QuicEndpointChoice {
    server: Option<quinn::ServerConfig>,
    server_identity: Option<quic::NetworkServerIdentity>,
    client: Option<quinn::ClientConfig>,
    client_trust: Option<quic::QuicClientTrust>,
    server_authenticator: Option<std::sync::Arc<dyn AuthHandler>>,
    client_credentials: Option<NetworkCredentials>,
    insecure_client: bool,
}

impl EndpointFactory {
    pub(crate) fn new(choice: Option<TransportChoice>, auth: Option<std::sync::Arc<dyn AuthHandler>>) -> Self {
        let choice = match choice.map(TransportChoice::into_config).map(|config| config.kind) {
            #[cfg(any(feature = "quic", feature = "websocket"))]
            Some(TransportConfigKind::Listeners(listeners)) => EndpointChoice::Listeners(listeners),
            #[cfg(feature = "websocket")]
            Some(TransportConfigKind::WebSocket { config, authenticator }) => {
                EndpointChoice::WebSocket { config, authenticator }
            }
            None => EndpointChoice::Unconfigured,
            #[cfg(feature = "quic")]
            Some(TransportConfigKind::Quic(config)) => EndpointChoice::Quic(Box::new(QuicEndpointChoice {
                server: None,
                server_identity: config.server_identity,
                client: None,
                client_trust: config.client_trust,
                server_authenticator: config.server_authenticator,
                client_credentials: config.client_credentials,
                insecure_client: false,
            })),
            Some(TransportConfigKind::Loopback { fabric, local }) => EndpointChoice::Loopback {
                fabric,
                local,
                faults: None,
            },
            Some(TransportConfigKind::FaultyLoopback { fabric, local, faults }) => EndpointChoice::Loopback {
                fabric,
                local,
                faults: Some(faults),
            },
        };

        #[cfg(not(feature = "quic"))]
        let _ = auth;
        Self {
            choice,
            #[cfg(feature = "quic")]
            auth,
        }
    }

    /// Replace the restartable endpoint configuration before opening a new
    /// session while preserving the application auth handler.
    pub(crate) fn reconfigure(&mut self, choice: TransportChoice) {
        #[cfg(feature = "quic")]
        {
            let auth = self.auth.clone();
            *self = Self::new(Some(choice), auth);
        }
        #[cfg(not(feature = "quic"))]
        {
            *self = Self::new(Some(choice), None);
        }
    }

    pub(crate) fn open(&mut self, mode: EndpointMode, addr: SocketAddr) -> Result<ActiveTransport, TransportError> {
        match &mut self.choice {
            #[cfg(any(feature = "quic", feature = "websocket"))]
            EndpointChoice::Listeners(listeners) => match mode {
                EndpointMode::Server => listeners.open().map(ActiveTransport::Listeners),
                EndpointMode::Client => Err(TransportError::Backend("server listeners cannot start a client".into())),
            },
            #[cfg(feature = "websocket")]
            EndpointChoice::WebSocket { config, authenticator } => match mode {
                EndpointMode::Server => Ok(ActiveTransport::WebSocket(websocket::WebSocketTransport::listen(
                    addr,
                    config.clone(),
                    authenticator.clone(),
                )?)),
                EndpointMode::Client => Err(TransportError::Backend(
                    "WebSocket listeners cannot start as clients".into(),
                )),
            },
            #[cfg(feature = "quic")]
            EndpointChoice::Quic(config) => match mode {
                EndpointMode::Server => {
                    let authenticator = config
                        .server_authenticator
                        .clone()
                        .or_else(|| self.auth.clone())
                        .ok_or_else(|| {
                            TransportError::Backend(
                                "QUIC server authenticator required; configure an explicit join-ticket verifier".into(),
                            )
                        })?;
                    let transport = match config.server.clone() {
                        Some(config) => quic::QuicTransport::listen_with_config(addr, config, authenticator.clone())?,
                        None => match config.server_identity.as_ref() {
                            Some(identity) => {
                                quic::QuicTransport::listen_with_identity_and_auth(addr, identity, authenticator)?
                            }
                            None => {
                                return Err(TransportError::Backend(
                                    "QUIC server identity required; configure an authenticated server endpoint".into(),
                                ));
                            }
                        },
                    };
                    Ok(ActiveTransport::Quic(transport))
                }
                EndpointMode::Client => {
                    let credentials = config.client_credentials.clone().ok_or_else(|| {
                        TransportError::Backend(
                            "QUIC client credentials required; configure an explicit join ticket".into(),
                        )
                    })?;
                    let transport = match config.client.clone() {
                        Some(client) => {
                            quic::QuicTransport::client_with_config_and_credentials_for_peer(client, addr, credentials)?
                        }
                        _ => {
                            if let Some(trust) = config.client_trust.as_ref() {
                                quic::QuicTransport::client_with_trust_and_credentials_for_peer(
                                    trust,
                                    addr,
                                    credentials,
                                )?
                            } else if config.insecure_client {
                                #[cfg(any(test, feature = "insecure-skip-verify"))]
                                {
                                    quic::QuicTransport::client_with_insecure_verifier_and_credentials_for_peer(
                                        addr,
                                        credentials,
                                    )?
                                }
                                #[cfg(not(any(test, feature = "insecure-skip-verify")))]
                                {
                                    return Err(TransportError::Backend(
                                        "insecure QUIC verifier is not compiled in".into(),
                                    ));
                                }
                            } else {
                                quic::QuicTransport::client_with_credentials_for_peer(addr, credentials)?
                            }
                        }
                    };
                    Ok(ActiveTransport::Quic(transport))
                }
            },
            EndpointChoice::Loopback { fabric, local, faults } => {
                let bind = match mode {
                    EndpointMode::Client => *local,
                    EndpointMode::Server => addr,
                };
                match faults {
                    Some(faults) => Ok(ActiveTransport::FaultyLoopback(fabric.faulty_endpoint(bind, *faults))),
                    None => Ok(ActiveTransport::Loopback(fabric.endpoint(bind))),
                }
            }
            EndpointChoice::Unconfigured => Err(TransportError::Backend(
                "no transport configured for this network session".into(),
            )),
        }
    }
}
