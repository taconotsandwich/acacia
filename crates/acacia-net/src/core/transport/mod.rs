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

use bytes::Bytes;
use thiserror::Error;

use crate::core::auth::{AcceptAll, AuthHandler};
use crate::core::channel::ChannelKind;
use crate::core::error::DisconnectReason;

pub mod loopback;
#[cfg(feature = "quic")]
pub mod quic;

/// Errors a `Transport` can emit on a send call.
#[derive(Debug, Error)]
pub enum TransportError {
    #[error("connection {0:?} not found")]
    UnknownConnection(String),
    #[error("transport queue full")]
    Backpressure,
    #[error("transport closed")]
    Closed,
    #[error("other: {0}")]
    Other(String),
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

    fn send(
        &mut self,
        conn: Self::ConnectionId,
        channel: ChannelKind,
        payload: Bytes,
    ) -> Result<(), TransportError>;

    fn disconnect(&mut self, conn: Self::ConnectionId);

    /// Initiate an outbound connection. The semantics of `addr` is
    /// transport-defined (TCP/UDP address for QUIC; fabric address for
    /// loopback).
    fn connect(&mut self, addr: SocketAddr) -> Result<Self::ConnectionId, TransportError>;
}

/// Restartable endpoint configuration for a
/// [`crate::core::net::NetworkSession`].
pub enum TransportConfig {
    /// Native QUIC with explicit server identity and/or verified client
    /// trust policy.
    #[cfg(feature = "quic")]
    Quic(quic::QuicEndpointConfig),
    /// Advanced escape hatch with caller-provided Quinn configuration.
    /// Prefer [`Self::Quic`] so TLS name and trust remain visible in Acacia's
    /// engine-level contract.
    #[cfg(feature = "quic")]
    QuicAdvanced {
        server: Option<quinn::ServerConfig>,
        client: Option<quinn::ClientConfig>,
    },
    /// Explicitly insecure QUIC client for tests and local harnesses only.
    #[cfg(all(feature = "quic", any(test, feature = "insecure-skip-verify")))]
    QuicClientInsecure,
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

#[cfg(feature = "quic")]
impl TransportConfig {
    /// Dedicated-server QUIC configuration.
    pub fn quic_server(identity: quic::QuicServerIdentity) -> Self {
        Self::Quic(quic::QuicEndpointConfig::server(identity))
    }

    /// Client QUIC configuration with explicit verified trust.
    pub fn quic_client(trust: quic::QuicClientTrust) -> Self {
        Self::Quic(quic::QuicEndpointConfig::client(trust))
    }
}

/// Transitional transport selector retained for existing plugin callers.
///
/// Selecting a transport does not open a socket or register a loopback
/// endpoint. Endpoint construction is deferred until the session receives a
/// start command.
pub enum TransportChoice {
    /// Native QUIC with production WebPKI verification for clients. Server
    /// startup is rejected until an identity is explicitly configured.
    #[cfg(feature = "quic")]
    Quic,
    /// Native QUIC with explicit server identity and/or client trust.
    #[cfg(feature = "quic")]
    QuicTls(quic::QuicEndpointConfig),
    /// Native QUIC with caller-provided Quinn configurations. A missing side
    /// uses Acacia's secure default for that side.
    #[cfg(feature = "quic")]
    QuicAdvanced {
        server: Option<quinn::ServerConfig>,
        client: Option<quinn::ClientConfig>,
    },
    /// Legacy spelling retained while callers move endpoint startup to
    /// `NetworkSession::start_server`.
    #[cfg(feature = "quic")]
    QuicListen(SocketAddr),
    /// Legacy spelling retained while callers move endpoint startup to
    /// `NetworkSession::start_client`.
    #[cfg(feature = "quic")]
    QuicClient,
    /// Explicitly insecure QUIC client for tests and local harnesses only.
    #[cfg(all(feature = "quic", any(test, feature = "insecure-skip-verify")))]
    QuicClientInsecure,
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
    /// One-shot pre-built transport. Prefer a configuration variant for
    /// restartable sessions.
    #[cfg(feature = "quic")]
    BuiltQuic(Box<quic::QuicTransport>),
    /// One-shot pre-built transport. Prefer [`Self::Loopback`] when possible.
    BuiltLoopback(Box<loopback::LoopbackTransport>),
    /// One-shot pre-built deterministic fault transport.
    BuiltFaultyLoopback(Box<loopback::FaultyLoopbackTransport>),
}

impl From<TransportConfig> for TransportChoice {
    fn from(config: TransportConfig) -> Self {
        match config {
            #[cfg(feature = "quic")]
            TransportConfig::Quic(config) => Self::QuicTls(config),
            #[cfg(feature = "quic")]
            TransportConfig::QuicAdvanced { server, client } => {
                Self::QuicAdvanced { server, client }
            }
            #[cfg(all(feature = "quic", any(test, feature = "insecure-skip-verify")))]
            TransportConfig::QuicClientInsecure => Self::QuicClientInsecure,
            TransportConfig::Loopback { fabric, local } => Self::Loopback { fabric, local },
            TransportConfig::FaultyLoopback {
                fabric,
                local,
                faults,
            } => Self::FaultyLoopback {
                fabric,
                local,
                faults,
            },
        }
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
    #[cfg(feature = "quic")]
    Quic(quic::QuicTransport),
    Loopback(loopback::LoopbackTransport),
    FaultyLoopback(loopback::FaultyLoopbackTransport),
}

impl ActiveTransport {
    pub(crate) fn poll(&mut self, ctx: &mut TransportContext<u64>) {
        match self {
            #[cfg(feature = "quic")]
            Self::Quic(transport) => transport.poll(ctx),
            Self::Loopback(transport) => transport.poll(ctx),
            Self::FaultyLoopback(transport) => transport.poll(ctx),
        }
    }

    pub(crate) fn send(
        &mut self,
        conn: u64,
        channel: ChannelKind,
        payload: Bytes,
    ) -> Result<(), TransportError> {
        match self {
            #[cfg(feature = "quic")]
            Self::Quic(transport) => transport.send(conn, channel, payload),
            Self::Loopback(transport) => transport.send(conn, channel, payload),
            Self::FaultyLoopback(transport) => transport.send(conn, channel, payload),
        }
    }

    pub(crate) fn disconnect(&mut self, conn: u64) {
        match self {
            #[cfg(feature = "quic")]
            Self::Quic(transport) => transport.disconnect(conn),
            Self::Loopback(transport) => transport.disconnect(conn),
            Self::FaultyLoopback(transport) => transport.disconnect(conn),
        }
    }

    pub(crate) fn connect(&mut self, addr: SocketAddr) -> Result<u64, TransportError> {
        match self {
            #[cfg(feature = "quic")]
            Self::Quic(transport) => transport.connect(addr),
            Self::Loopback(transport) => transport.connect(addr),
            Self::FaultyLoopback(transport) => transport.connect(addr),
        }
    }
}

/// Restartable endpoint source owned by the network driver.
pub(crate) struct EndpointFactory {
    choice: EndpointChoice,
    #[cfg(feature = "quic")]
    auth: std::sync::Arc<dyn AuthHandler>,
}

enum EndpointChoice {
    #[cfg(feature = "quic")]
    Quic {
        server: Option<quinn::ServerConfig>,
        server_identity: Option<quic::QuicServerIdentity>,
        client: Option<quinn::ClientConfig>,
        client_trust: Option<quic::QuicClientTrust>,
        insecure_client: bool,
    },
    Loopback {
        fabric: loopback::LoopbackFabric,
        local: SocketAddr,
        faults: Option<loopback::LoopbackFaults>,
    },
    OneShot(Option<ActiveTransport>),
    #[cfg(not(feature = "quic"))]
    Unconfigured,
}

impl EndpointFactory {
    pub(crate) fn new(
        choice: Option<TransportChoice>,
        auth: Option<std::sync::Arc<dyn AuthHandler>>,
    ) -> Self {
        let auth = auth.unwrap_or_else(|| std::sync::Arc::new(AcceptAll));
        #[cfg(feature = "quic")]
        let choice = choice.unwrap_or(TransportChoice::Quic);
        #[cfg(not(feature = "quic"))]
        let Some(choice) = choice
        else {
            let _ = auth;
            return Self {
                choice: EndpointChoice::Unconfigured,
            };
        };

        let choice = match choice {
            #[cfg(feature = "quic")]
            TransportChoice::Quic
            | TransportChoice::QuicListen(_)
            | TransportChoice::QuicClient => EndpointChoice::Quic {
                server: None,
                server_identity: None,
                client: None,
                client_trust: None,
                insecure_client: false,
            },
            #[cfg(feature = "quic")]
            TransportChoice::QuicTls(config) => EndpointChoice::Quic {
                server: None,
                server_identity: config.server_identity,
                client: None,
                client_trust: config.client_trust,
                insecure_client: false,
            },
            #[cfg(feature = "quic")]
            TransportChoice::QuicAdvanced { server, client } => EndpointChoice::Quic {
                server,
                server_identity: None,
                client,
                client_trust: None,
                insecure_client: false,
            },
            #[cfg(all(feature = "quic", any(test, feature = "insecure-skip-verify")))]
            TransportChoice::QuicClientInsecure => EndpointChoice::Quic {
                server: None,
                server_identity: None,
                client: None,
                client_trust: None,
                insecure_client: true,
            },
            TransportChoice::Loopback { fabric, local } => EndpointChoice::Loopback {
                fabric,
                local,
                faults: None,
            },
            TransportChoice::FaultyLoopback {
                fabric,
                local,
                faults,
            } => EndpointChoice::Loopback {
                fabric,
                local,
                faults: Some(faults),
            },
            #[cfg(feature = "quic")]
            TransportChoice::BuiltQuic(transport) => {
                EndpointChoice::OneShot(Some(ActiveTransport::Quic(*transport)))
            }
            TransportChoice::BuiltLoopback(transport) => {
                EndpointChoice::OneShot(Some(ActiveTransport::Loopback(*transport)))
            }
            TransportChoice::BuiltFaultyLoopback(transport) => {
                EndpointChoice::OneShot(Some(ActiveTransport::FaultyLoopback(*transport)))
            }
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
            *self = Self::new(Some(choice), Some(auth));
        }
        #[cfg(not(feature = "quic"))]
        {
            *self = Self::new(Some(choice), None);
        }
    }

    pub(crate) fn open(
        &mut self,
        mode: EndpointMode,
        addr: SocketAddr,
    ) -> Result<ActiveTransport, TransportError> {
        match &mut self.choice {
            #[cfg(feature = "quic")]
            EndpointChoice::Quic {
                server,
                server_identity,
                client,
                client_trust,
                insecure_client,
            } => match mode {
                EndpointMode::Server => {
                    let transport = match server.clone() {
                        Some(config) => quic::QuicTransport::listen_with_config(
                            addr,
                            config,
                            self.auth.clone(),
                        )?,
                        None => match server_identity.as_ref() {
                            Some(identity) => quic::QuicTransport::listen_with_identity_and_auth(
                                addr,
                                identity,
                                self.auth.clone(),
                            )?,
                            None => {
                                return Err(TransportError::Other(
                                    "QUIC server identity required; use TransportConfig::quic_server or an explicit local-development identity".into(),
                                ));
                            }
                        },
                    };
                    Ok(ActiveTransport::Quic(transport))
                }
                EndpointMode::Client => {
                    let transport = if let Some(config) = client.clone() {
                        quic::QuicTransport::client_with_config_for_peer(config, addr)?
                    } else if let Some(trust) = client_trust.as_ref() {
                        quic::QuicTransport::client_with_trust_for_peer(trust, addr)?
                    } else if *insecure_client {
                        #[cfg(any(test, feature = "insecure-skip-verify"))]
                        {
                            quic::QuicTransport::client_with_insecure_verifier_for_peer(addr)?
                        }
                        #[cfg(not(any(test, feature = "insecure-skip-verify")))]
                        {
                            return Err(TransportError::Other(
                                "insecure QUIC verifier is not compiled in".into(),
                            ));
                        }
                    } else {
                        quic::QuicTransport::client_for_peer(addr)?
                    };
                    Ok(ActiveTransport::Quic(transport))
                }
            },
            EndpointChoice::Loopback {
                fabric,
                local,
                faults,
            } => {
                let bind = match mode {
                    EndpointMode::Client => *local,
                    EndpointMode::Server => addr,
                };
                match faults {
                    Some(faults) => Ok(ActiveTransport::FaultyLoopback(
                        fabric.faulty_endpoint(bind, *faults),
                    )),
                    None => Ok(ActiveTransport::Loopback(fabric.endpoint(bind))),
                }
            }
            EndpointChoice::OneShot(transport) => transport.take().ok_or_else(|| {
                TransportError::Other(
                    "pre-built transport was already consumed; configure a restartable endpoint"
                        .into(),
                )
            }),
            #[cfg(not(feature = "quic"))]
            EndpointChoice::Unconfigured => Err(TransportError::Other(
                "no transport configured for this network session".into(),
            )),
        }
    }
}
