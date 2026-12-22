use std::io;
use std::net::{SocketAddr, ToSocketAddrs};

use crate::core::auth::NetworkCredentials;
use crate::core::error::NetError;

use super::endpoint::{NetworkEndpoint, NetworkTransportKind};
use super::quic::QuicClientTrust;

/// What a client connects to, how it verifies the server, and what it presents.
///
/// `endpoint` is a QUIC endpoint: a session started from Rust has no WebSocket
/// client.
#[derive(Clone, Debug)]
pub struct NetworkClientOptions {
    pub endpoint: NetworkEndpoint,
    pub quic_trust: QuicClientTrust,
    pub credentials: NetworkCredentials,
}

impl NetworkClientOptions {
    /// The first address the endpoint's host resolves to. Resolving a name
    /// blocks on the system resolver.
    pub(crate) fn peer_address(&self) -> Result<SocketAddr, NetError> {
        if self.endpoint.transport() == NetworkTransportKind::WebSocket {
            return Err(NetError::Transport(
                "a Rust client connects to a `quic://` endpoint: there is no WebSocket client in Rust".into(),
            ));
        }
        (self.endpoint.host(), self.endpoint.port())
            .to_socket_addrs()
            .and_then(|mut addresses| addresses.next().ok_or_else(|| io::ErrorKind::NotFound.into()))
            .map_err(|error| NetError::Transport(format!("the client endpoint's host did not resolve: {error}")))
    }
}
