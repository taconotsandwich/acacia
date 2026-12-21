//! Cross-crate engine plumbing for `acacia-net`. Never re-exported by the
//! game-facing `acacia` facade.

use std::net::SocketAddr;
#[cfg(any(feature = "quic", feature = "websocket"))]
use std::sync::Arc;

#[cfg(any(feature = "quic", feature = "websocket"))]
use crate::core::auth::AuthHandler;
use crate::core::auth::ClientData;
use crate::core::channel::ChannelKind;
use crate::core::error::NetError;
use crate::core::message::{MessageTypeId, NetInbox, NetIncoming};
use crate::core::net::{ConnectionId, NetSession, SessionStatus};
use crate::core::transport::TransportConfig;
#[cfg(any(feature = "quic", feature = "websocket"))]
use crate::core::transport::TransportError;
#[cfg(any(feature = "quic", feature = "websocket"))]
use crate::core::transport::listeners::{NetworkListener, ServerListeners};
use crate::core::transport::loopback::{LoopbackFabric, LoopbackFaults};
#[cfg(feature = "quic")]
use crate::core::transport::quic::{NetworkServerIdentity, QuicEndpointConfig};
#[cfg(feature = "websocket")]
use crate::core::transport::websocket::{WebSocketServerConfig, WebSocketServerSecurity};

#[cfg(feature = "interest")]
pub use crate::interest::visibility::InterestVisibility;

/// Seal supertrait holding the derive-generated wire identity and compression
/// metadata for [`crate::NetMessage`].
pub trait NetMessageEngine: crate::core::wire::NetWire + Send + Sync + 'static {
    /// If true, the codec emits this message LZ4-compressed when the `compress`
    /// feature is enabled.
    const COMPRESS: bool = false;

    fn type_id() -> MessageTypeId;
    fn type_name() -> &'static str;
}

/// Seal supertrait holding the derive-generated serialization and delta methods
/// for [`crate::Replicated`].
#[cfg(feature = "replication")]
pub trait ReplicatedEngine: Sized + Send + Sync + 'static + serde::Serialize + serde::de::DeserializeOwned {
    fn wire_id() -> crate::replication::wire::ReplicatedTypeId;
    fn wire_type_name() -> &'static str;
    fn field_count() -> usize;
    fn field_names() -> &'static [&'static str];
    fn encode_full_into(&self, out: &mut Vec<u8>);
    fn decode_full(bytes: &[u8]) -> Result<Self, crate::core::codec::ReplicationCodecError>;
    fn encode_delta(&self, baseline: &Self) -> Option<Vec<u8>>;
    fn apply_delta(&mut self, bytes: &[u8]) -> Result<(), crate::core::codec::ReplicationCodecError>;
}

pub fn session_status(session: &NetSession) -> SessionStatus {
    session.status()
}

pub fn authenticated_client_data(session: &NetSession, conn: ConnectionId) -> Option<ClientData> {
    session.authenticated_client_data(conn)
}

pub fn send_raw(
    session: &NetSession,
    conn: ConnectionId,
    type_id: MessageTypeId,
    channel: ChannelKind,
    payload: &[u8],
) -> Result<(), NetError> {
    session.send_raw(conn, type_id, channel, payload)
}

pub fn broadcast_raw(
    session: &NetSession,
    type_id: MessageTypeId,
    channel: ChannelKind,
    payload: &[u8],
) -> Result<(), NetError> {
    session.broadcast_raw(type_id, channel, payload)
}

pub fn register_raw_send(session: &NetSession, type_id: MessageTypeId, channel: ChannelKind) -> Result<(), NetError> {
    session.register_raw_send(type_id, channel)
}

#[cfg(feature = "script-bridge")]
pub fn has_raw_inbox(session: &NetSession, type_id: MessageTypeId) -> bool {
    session.has_raw_inbox(type_id)
}

pub fn drain_incoming<T>(inbox: &NetInbox<T>) -> Vec<NetIncoming<T>> {
    inbox.drain_incoming()
}

pub fn loopback_transport(fabric: LoopbackFabric, local: SocketAddr) -> TransportConfig {
    TransportConfig::loopback(fabric, local)
}

pub fn faulty_loopback_transport(fabric: LoopbackFabric, local: SocketAddr, faults: LoopbackFaults) -> TransportConfig {
    TransportConfig::faulty_loopback(fabric, local, faults)
}

#[cfg(feature = "websocket")]
pub fn websocket_transport(
    path: impl Into<String>,
    security: WebSocketServerSecurity,
    allowed_origins: Vec<String>,
    authenticator: Arc<dyn AuthHandler>,
) -> Result<TransportConfig, NetError> {
    let config = WebSocketServerConfig::new(path, security)?.with_allowed_origins(allowed_origins)?;
    Ok(TransportConfig::websocket_internal(config, authenticator))
}

#[cfg(any(feature = "quic", feature = "websocket"))]
pub fn server_listeners_with_auth(
    listeners: Vec<NetworkListener>,
    authenticator: Arc<dyn AuthHandler>,
) -> Result<ServerListeners, TransportError> {
    ServerListeners::with_auth(listeners, authenticator)
}

#[cfg(feature = "quic")]
pub fn quic_endpoint_server_with_auth(
    identity: NetworkServerIdentity,
    authenticator: Arc<dyn AuthHandler>,
) -> QuicEndpointConfig {
    QuicEndpointConfig::server_with_auth(identity, authenticator)
}

#[cfg(feature = "quic")]
pub fn quic_endpoint_with_auth(config: QuicEndpointConfig, authenticator: Arc<dyn AuthHandler>) -> QuicEndpointConfig {
    config.with_auth(authenticator)
}

#[cfg(feature = "quic")]
pub fn quic_server_transport_with_auth(
    identity: NetworkServerIdentity,
    authenticator: Arc<dyn AuthHandler>,
) -> TransportConfig {
    TransportConfig::quic_server_with_auth(identity, authenticator)
}
