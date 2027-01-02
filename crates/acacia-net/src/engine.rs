//! Cross-crate engine plumbing for `acacia-net`. Never re-exported by the
//! game-facing `acacia` facade.

use std::net::SocketAddr;
#[cfg(any(feature = "quic", feature = "websocket"))]
use std::sync::Arc;
#[cfg(feature = "script-bridge")]
use std::sync::PoisonError;
use std::time::Duration;

#[cfg(feature = "script-bridge")]
use acacia_core::Entity;
#[cfg(feature = "script-bridge")]
use acacia_ecs::World;
#[cfg(feature = "script-bridge")]
use acacia_scripting_core::{ManagedScriptStore, ScriptTypeId};

#[cfg(any(feature = "quic", feature = "websocket"))]
use crate::core::auth::AuthHandler;
use crate::core::auth::ClientData;
use crate::core::channel::ChannelKind;
use crate::core::clock::{SystemTime, UNIX_EPOCH};
use crate::core::error::NetError;
#[cfg(feature = "script-bridge")]
#[cfg(any(feature = "quic", feature = "websocket"))]
use crate::core::join_ticket::{JoinTicketIdentity, JoinTicketValidationError};
use crate::core::message::MessageTypeId;
#[cfg(feature = "script-bridge")]
#[cfg(any(feature = "quic", feature = "websocket"))]
use crate::core::net::NetEvent;
use crate::core::net::{ConnectionId, NetSession, SessionRole, SessionStatus};
#[cfg(feature = "script-bridge")]
use crate::core::runtime::RawInboxBuffer;
use crate::core::transport::TransportConfig;
#[cfg(any(feature = "quic", feature = "websocket"))]
use crate::core::transport::TransportError;
#[cfg(any(feature = "quic", feature = "websocket"))]
use crate::core::transport::listeners::{NetworkListener, NetworkServerOptions};
use crate::core::transport::loopback::{LoopbackFabric, LoopbackFaults};
#[cfg(feature = "quic")]
use crate::core::transport::quic::{NetworkServerIdentity, QuicEndpointConfig};
#[cfg(feature = "websocket")]
use crate::core::transport::websocket::{WebSocketServerConfig, WebSocketServerSecurity};
#[cfg(feature = "script-bridge")]
use crate::interest::{InterestError, InterestTracker};
#[cfg(feature = "script-bridge")]
use crate::replication::{
    NetworkIdentityError, NetworkScriptCommands, ReplicationBridgeError, ReplicationBridgeSession, ReplicationStatus,
};
#[cfg(feature = "script-bridge")]
use crate::rpc::{RpcTarget, ScriptRpcError, ScriptRpcExecution, ScriptRpcInbox, script_commands::ScriptRpcRequest};

#[cfg(feature = "replication")]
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

/// Receive raw messages of `type_id` on `channel`. A type that already has an
/// inbox, raw or typed, keeps it.
#[cfg(feature = "script-bridge")]
pub fn register_raw_recv(session: &NetSession, type_id: MessageTypeId, channel: ChannelKind) -> Result<(), NetError> {
    session.register_raw_wire(type_id, channel)?;
    if session.has_raw_inbox(type_id) {
        return Ok(());
    }
    session.register_raw_recv(type_id, channel).map(|_inbox| ())
}

/// The raw inbox of one message type, held under its lock.
#[cfg(feature = "script-bridge")]
pub struct RawInboxReader<'a>(&'a mut RawInboxBuffer);

#[cfg(feature = "script-bridge")]
impl RawInboxReader<'_> {
    /// How many messages wait.
    pub fn message_count(&self) -> usize {
        self.0.len()
    }

    /// The payload byte count of the message [`Self::pop`] returns next.
    pub fn next_payload_len(&self) -> Option<usize> {
        self.0.front_payload_len()
    }

    pub fn pop(&mut self) -> Option<(ConnectionId, ChannelKind, Vec<u8>)> {
        self.0.pop_front()
    }
}

/// Run `read` on the raw inbox of `type_id`, or return `None` when that type
/// has no inbox. The inbox stays locked until `read` returns.
#[cfg(feature = "script-bridge")]
pub fn read_raw_inbox<R>(
    session: &NetSession,
    type_id: MessageTypeId,
    read: impl FnOnce(&mut RawInboxReader<'_>) -> R,
) -> Result<Option<R>, PoisonError<()>> {
    let Some(inbox) = session.runtime.raw_inbox_handle(type_id) else {
        return Ok(None);
    };
    let mut inbox = inbox.lock().map_err(|_| PoisonError::new(()))?;
    Ok(Some(read(&mut RawInboxReader(&mut inbox))))
}

/// Take the pending lifecycle events and apply them to the session's own
/// connection records. The caller publishes them to the engine event queue.
#[cfg(feature = "script-bridge")]
#[cfg(any(feature = "quic", feature = "websocket"))]
pub fn drain_events(session: &NetSession) -> Vec<NetEvent> {
    let events = session.runtime.drain_events();
    crate::core::plugin::dispatch_events_to_session_and_queue(Some(session), &events, None);
    events
}

/// Decode the identity of a join ticket an external authenticator accepted.
/// The signature, audience, clock and replay checks belong to that
/// authenticator; only the ticket envelope is validated here.
#[cfg(feature = "script-bridge")]
#[cfg(any(feature = "quic", feature = "websocket"))]
pub fn decode_validated_ticket_identity(ticket: &[u8]) -> Result<JoinTicketIdentity, JoinTicketValidationError> {
    crate::core::join_ticket::decode_validated_ticket_identity(ticket)
}

/// When a join ticket was issued and when it expires, in the whole Unix
/// seconds the ticket holds. The type of the dates differs between platforms.
pub fn join_ticket_unix_seconds(identity: &crate::core::join_ticket::JoinTicketIdentity) -> (u64, u64) {
    let seconds = |time: SystemTime| time.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
    (seconds(identity.issued_at), seconds(identity.expires_at))
}

/// The wire id of the script replication batches a transport carries.
#[cfg(feature = "script-bridge")]
pub fn replication_batch_type_id() -> MessageTypeId {
    crate::replication::native_transport::message_type_id()
}

/// Start the next generation of the replication bridge in `role`.
#[cfg(feature = "script-bridge")]
pub fn restart_replication_bridge(
    bridge: &ReplicationBridgeSession,
    role: SessionRole,
) -> Result<(), ReplicationBridgeError> {
    bridge.restart(role).map(|_generation| ())
}

/// Whether script replication with `peer` is ready in the bridge's current
/// generation.
#[cfg(feature = "script-bridge")]
pub fn replication_peer_ready(world: &World, peer: ConnectionId) -> bool {
    world.get_resource::<ReplicationBridgeSession>().is_some_and(|bridge| {
        world
            .get_resource::<ReplicationStatus>()
            .is_some_and(|status| status.current_peer_ready(&bridge, peer))
    })
}

/// Validate an ownership change now and apply it when the running script
/// callback commits. See [`crate::replication::set_network_owner`].
#[cfg(feature = "script-bridge")]
pub fn defer_network_owner(
    world: &World,
    entity: Entity,
    owner: Option<ConnectionId>,
) -> Result<(), NetworkIdentityError> {
    let generation = crate::replication::identity::validate_world_owner_change(world, entity, owner)?;
    world
        .get_resource::<NetworkScriptCommands>()
        .ok_or(NetworkIdentityError::CommandsUnavailable)?
        .set_owner(entity, owner, generation)
}

/// Validate a peer disconnect now and apply it when the running script
/// callback commits. See [`crate::replication::disconnect_network_peer`].
#[cfg(feature = "script-bridge")]
pub fn defer_network_peer_disconnect(world: &World, peer: ConnectionId) -> Result<(), NetworkIdentityError> {
    let (generation, connected) = crate::replication::identity::validate_world_peer_disconnect(world, peer)?;
    if !connected {
        return Ok(());
    }
    world
        .get_resource::<NetworkScriptCommands>()
        .ok_or(NetworkIdentityError::CommandsUnavailable)?
        .disconnect(peer, generation)
}

/// The authority's interest tracker, with its clients brought in line with
/// the connected peers.
#[cfg(feature = "script-bridge")]
pub fn world_interest_tracker(world: &mut World) -> Result<acacia_ecs::MutRef<'_, InterestTracker>, InterestError> {
    crate::interest::script::world_interest_tracker(world)
}

/// Acknowledge the input of the server RPC whose callback is running, once
/// that callback commits.
#[cfg(feature = "script-bridge")]
pub fn acknowledge_rpc_input(world: &World) -> Result<(), ScriptRpcError> {
    world
        .get_resource::<ScriptRpcExecution>()
        .ok_or(ScriptRpcError::CommandsUnavailable)?
        .acknowledge()
}

/// An RPC from a live managed script, admitted against the current session.
#[cfg(feature = "script-bridge")]
pub struct ManagedScriptRpc(ScriptRpcRequest);

#[cfg(feature = "script-bridge")]
impl ManagedScriptRpc {
    /// Admit a call of `method` from the script `attachment` on `entity`.
    pub fn admit(
        world: &World,
        entity: Entity,
        (script_type, attachment): (ScriptTypeId, u64),
        method: u64,
        target: Option<RpcTarget>,
        payload: Vec<u8>,
    ) -> Result<Self, ScriptRpcError> {
        let descriptor = world
            .get_resource::<ScriptRpcInbox>()
            .and_then(|inbox| inbox.method(method))
            .ok_or(ScriptRpcError::UnknownMethod)?;
        if descriptor.script_type != script_type.value()
            || world.get_resource::<ManagedScriptStore>().and_then(|store| {
                store
                    .get(entity, script_type)
                    .map(|entry| entry.slot().gc_handle != 0 && entry.attachment_identity() == attachment)
            }) != Some(true)
        {
            return Err(ScriptRpcError::UnknownEntity);
        }
        let generation = crate::rpc::admission::preflight(world, entity, method, target)?;
        Ok(Self(ScriptRpcRequest {
            permit: None,
            entity,
            method,
            target,
            payload,
            generation,
            managed_attachment: Some((script_type, attachment)),
            #[cfg(feature = "native-script-replication")]
            native_attachment: None,
        }))
    }

    /// Queue the call to go out when the running script callback commits.
    pub fn defer(self, world: &World) -> Result<(), ScriptRpcError> {
        world
            .get_resource::<NetworkScriptCommands>()
            .ok_or(ScriptRpcError::CommandsUnavailable)?
            .send_rpc(self.0)
    }

    /// Queue the call on the session now.
    pub fn send(self, world: &mut World) -> Result<(), ScriptRpcError> {
        self.0.apply(world)
    }
}

/// How long a server or host start waits for its listeners to bind. A bind
/// that fails ends the wait at once.
#[cfg(any(feature = "quic", feature = "websocket"))]
pub const LISTENER_BIND_TIMEOUT: Duration = Duration::from_secs(5);

/// Session starts at a bare address, for the transports only the engine and
/// its tests choose. Without a transport, a start uses the one `NetPlugin` was
/// built with.
pub trait NetSessionEngine {
    fn start_client_at(&self, addr: SocketAddr, transport: Option<TransportConfig>) -> Result<ConnectionId, NetError>;

    /// Start a server or host. Returns before the endpoint binds.
    fn start_authority_at(
        &self,
        role: SessionRole,
        addr: SocketAddr,
        transport: Option<TransportConfig>,
    ) -> Result<(), NetError>;

    /// Start a server or host and wait at most `timeout` for the bind.
    fn start_authority_at_and_wait(
        &self,
        role: SessionRole,
        addr: SocketAddr,
        transport: Option<TransportConfig>,
        timeout: Duration,
    ) -> Result<(), NetError>;

    /// Connect a stopped session, or dial one more peer from a running one. A
    /// dial of `addr` that is still in flight is the one returned.
    fn connect(&self, addr: SocketAddr) -> Result<ConnectionId, NetError>;

    /// Abandon a dial, or close its connection when it has completed.
    fn cancel_connect(&self, conn: ConnectionId) -> Result<(), NetError>;
}

impl NetSessionEngine for NetSession {
    fn start_client_at(&self, addr: SocketAddr, transport: Option<TransportConfig>) -> Result<ConnectionId, NetError> {
        NetSession::start_client_at(self, addr, transport)
    }

    fn start_authority_at(
        &self,
        role: SessionRole,
        addr: SocketAddr,
        transport: Option<TransportConfig>,
    ) -> Result<(), NetError> {
        NetSession::start_authority_at(self, role, addr, transport)
    }

    fn start_authority_at_and_wait(
        &self,
        role: SessionRole,
        addr: SocketAddr,
        transport: Option<TransportConfig>,
        timeout: Duration,
    ) -> Result<(), NetError> {
        NetSession::start_authority_at_and_wait(self, role, addr, transport, timeout)
    }

    fn connect(&self, addr: SocketAddr) -> Result<ConnectionId, NetError> {
        NetSession::connect(self, addr)
    }

    fn cancel_connect(&self, conn: ConnectionId) -> Result<(), NetError> {
        NetSession::cancel_connect(self, conn)
    }
}

/// The connection that `raw` names on the wire or in the C ABI.
pub const fn connection_id(raw: u64) -> ConnectionId {
    ConnectionId(raw)
}

/// The number that names `conn` on the wire and in the C ABI.
pub const fn connection_id_raw(conn: ConnectionId) -> u64 {
    conn.0
}

/// A QUIC listener on `address`.
#[cfg(feature = "quic")]
pub fn quic_listener(address: SocketAddr, identity: NetworkServerIdentity) -> NetworkListener {
    NetworkListener::quic_at(address, identity)
}

/// A WebSocket listener on `address`.
#[cfg(feature = "websocket")]
pub fn websocket_listener(
    address: SocketAddr,
    path: impl Into<String>,
    security: WebSocketServerSecurity,
) -> Result<NetworkListener, NetError> {
    NetworkListener::websocket_at(address, path, security)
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
pub fn server_options_with_auth(
    listeners: Vec<NetworkListener>,
    authenticator: Arc<dyn AuthHandler>,
) -> Result<NetworkServerOptions, TransportError> {
    NetworkServerOptions::with_auth(listeners, authenticator)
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
