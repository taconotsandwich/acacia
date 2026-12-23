//! What the driver knows of each open connection, for the engine thread.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::MutexGuard;

use crate::core::auth::ClientData;
use crate::core::net::ConnectionId;
use crate::core::transport::ActiveTransport;
use crate::core::transport::endpoint::NetworkTransportKind;

use super::RuntimeShared;

#[derive(Clone)]
pub(crate) struct ConnectionRecord {
    /// Where the peer is.
    pub(crate) address: SocketAddr,
    /// What [`transport_kind`] says of the transport the connection is on.
    pub(crate) transport: Option<NetworkTransportKind>,
    /// Whom the server authenticated. A client has none for its server.
    pub(crate) client_data: Option<ClientData>,
}

impl RuntimeShared {
    pub(super) fn connection_records(&self) -> MutexGuard<'_, HashMap<ConnectionId, ConnectionRecord>> {
        self.connection_records
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }
}

/// What every connection of `transport` speaks. A transport in memory speaks
/// neither kind, and a server that listens for both does not say which of its
/// listeners took a connection.
pub(super) fn transport_kind(transport: &ActiveTransport) -> Option<NetworkTransportKind> {
    let endpoints = transport.bound().ok()?.endpoints;
    let kind = endpoints.first()?.transport();
    endpoints
        .iter()
        .all(|endpoint| endpoint.transport() == kind)
        .then_some(kind)
}

#[cfg(test)]
#[path = "../../tests/core/runtime/connection.rs"]
mod tests;
