//! Runtime inspection provider for networking (`"acacia.net"` domain).
//!
//! A capture reports the session and its connections. A command changes the
//! link conditions that the session simulates. What it set lasts as long as the
//! session's generation: a session that starts again reads its launch values.

use std::net::SocketAddr;

use acacia_binary::{BinaryError, typed_payload};
use acacia_ecs::World;
use acacia_inspection::{InspectionProvider, InspectionProviderError, InspectionRecord, identity};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::core::net::{ConnectionId, NetSession, NetStats, SessionRole, SessionState};
use crate::core::runtime::ConnectionRecord;
use crate::core::transport::endpoint::NetworkTransportKind;

/// Inspection domain registered for networking runtime statistics.
pub const NET_INSPECTION_DOMAIN: &str = "acacia.net";

/// Typed-payload schema tag for [`NetInspection`].
pub const NET_INSPECTION_PAYLOAD: &str = "acacia.net.inspection.summary";

/// Typed-payload schema tag for [`NetInspectionCommand`].
pub const NET_INSPECTION_COMMAND_PAYLOAD: &str = "acacia.net.inspection.command";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NetSessionRoleSnapshot {
    #[default]
    Offline,
    Client,
    Server,
    Host,
}

impl From<SessionRole> for NetSessionRoleSnapshot {
    fn from(role: SessionRole) -> Self {
        match role {
            SessionRole::Offline => Self::Offline,
            SessionRole::Client => Self::Client,
            SessionRole::Server => Self::Server,
            SessionRole::Host => Self::Host,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NetSessionStateSnapshot {
    #[default]
    Stopped,
    Starting,
    Connecting,
    Listening,
    Running,
    Stopping,
}

impl From<SessionState> for NetSessionStateSnapshot {
    fn from(state: SessionState) -> Self {
        match state {
            SessionState::Stopped => Self::Stopped,
            SessionState::Starting => Self::Starting,
            SessionState::Connecting => Self::Connecting,
            SessionState::Listening => Self::Listening,
            SessionState::Running => Self::Running,
            SessionState::Stopping => Self::Stopping,
        }
    }
}

/// Serializable snapshot mirroring [`NetStats`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetStatsSnapshot {
    pub connect_commands: u64,
    pub cancel_connect_commands: u64,
    pub disconnect_commands: u64,
    pub send_commands: u64,
    pub broadcast_commands: u64,
    pub command_backpressure: u64,
    pub command_byte_backpressure: u64,
    pub command_disconnected: u64,
    pub transport_errors: u64,
    pub connections_opened: u64,
    pub connections_closed: u64,
    pub frames_sent: u64,
    pub bytes_sent: u64,
    pub transport_payloads_received: u64,
    pub bytes_received: u64,
    pub frames_received: u64,
    pub frame_decode_errors: u64,
    pub partial_frames: u64,
    pub unknown_message_ids: u64,
    pub raw_messages_routed: u64,
    pub raw_inbox_messages_dropped: u64,
    pub raw_inbox_bytes_dropped: u64,
    pub typed_messages_routed: u64,
    pub typed_inbox_messages_dropped: u64,
    pub typed_inbox_bytes_dropped: u64,
    pub typed_decode_errors: u64,
    pub tap_messages_dropped: u64,
    pub tap_bytes_dropped: u64,
}

impl From<NetStats> for NetStatsSnapshot {
    fn from(stats: NetStats) -> Self {
        Self {
            connect_commands: stats.connect_commands,
            cancel_connect_commands: stats.cancel_connect_commands,
            disconnect_commands: stats.disconnect_commands,
            send_commands: stats.send_commands,
            broadcast_commands: stats.broadcast_commands,
            command_backpressure: stats.command_backpressure,
            command_byte_backpressure: stats.command_byte_backpressure,
            command_disconnected: stats.command_disconnected,
            transport_errors: stats.transport_errors,
            connections_opened: stats.connections_opened,
            connections_closed: stats.connections_closed,
            frames_sent: stats.frames_sent,
            bytes_sent: stats.bytes_sent,
            transport_payloads_received: stats.transport_payloads_received,
            bytes_received: stats.bytes_received,
            frames_received: stats.frames_received,
            frame_decode_errors: stats.frame_decode_errors,
            partial_frames: stats.partial_frames,
            unknown_message_ids: stats.unknown_message_ids,
            raw_messages_routed: stats.raw_messages_routed,
            raw_inbox_messages_dropped: stats.raw_inbox_messages_dropped,
            raw_inbox_bytes_dropped: stats.raw_inbox_bytes_dropped,
            typed_messages_routed: stats.typed_messages_routed,
            typed_inbox_messages_dropped: stats.typed_inbox_messages_dropped,
            typed_inbox_bytes_dropped: stats.typed_inbox_bytes_dropped,
            typed_decode_errors: stats.typed_decode_errors,
            tap_messages_dropped: stats.tap_messages_dropped,
            tap_bytes_dropped: stats.tap_bytes_dropped,
        }
    }
}

/// Serializable snapshot mirroring [`crate::authority::ValidationStats`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetValidationStatsSnapshot {
    pub passes: u64,
    pub owned_entities_seen: u64,
    pub validator_invocations: u64,
    pub missing_components: u64,
    pub baselines_seeded: u64,
    pub accepted: u64,
    pub clamped: u64,
    pub rejected: u64,
}

/// The link conditions a session simulates, in the units of the launch values
/// `net.sim.latency`, `net.sim.jitter` and `net.sim.loss`. All zero is a link
/// that is left alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NetLinkConditionsSnapshot {
    pub latency_ms: u32,
    pub jitter_ms: u32,
    pub loss_percent: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NetTransportKindSnapshot {
    Quic,
    WebSocket,
}

impl NetTransportKindSnapshot {
    /// The kind of one connection, which a kind that names none has not.
    fn of(kind: NetworkTransportKind) -> Option<Self> {
        match kind {
            NetworkTransportKind::Quic => Some(Self::Quic),
            NetworkTransportKind::WebSocket => Some(Self::WebSocket),
            NetworkTransportKind::Unspecified | NetworkTransportKind::MultipleListeners => None,
        }
    }
}

/// One open connection of the session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetConnectionSnapshot {
    /// The value of the connection's [`ConnectionId`].
    pub id: u64,
    /// Where the peer is.
    pub address: SocketAddr,
    /// `None` for a connection in memory, and on a server that listens for both
    /// kinds.
    pub transport: Option<NetTransportKindSnapshot>,
}

impl From<(ConnectionId, ConnectionRecord)> for NetConnectionSnapshot {
    fn from((id, record): (ConnectionId, ConnectionRecord)) -> Self {
        Self {
            id: id.0,
            address: record.address,
            transport: record.transport.and_then(NetTransportKindSnapshot::of),
        }
    }
}

/// Combined network and authority validation inspection payload.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NetInspection {
    pub has_session: bool,
    pub session_role: NetSessionRoleSnapshot,
    pub session_state: NetSessionStateSnapshot,
    pub generation: u64,
    pub connected_peers: u64,
    pub engine_events_dropped: u64,
    pub link_conditions: NetLinkConditionsSnapshot,
    /// In the order the game heard of them.
    pub connections: Vec<NetConnectionSnapshot>,
    pub stats: Option<NetStatsSnapshot>,
    pub validation: Option<NetValidationStatsSnapshot>,
}

/// Decode a [`NetInspection`] payload emitted on `"acacia.net"`.
pub fn decode_net_inspection(payload: &[u8]) -> Result<NetInspection, BinaryError> {
    typed_payload::decode(NET_INSPECTION_PAYLOAD, payload)
}

/// What a tool can change in a running session. The answer is the record of a
/// capture with the change in it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum NetInspectionCommand {
    /// Simulate these link conditions from now on. One that is `None` keeps its
    /// value. The limits are those of the launch values, and one condition
    /// outside its limits refuses the command.
    SetLinkConditions {
        latency_ms: Option<u32>,
        jitter_ms: Option<u32>,
        loss_percent: Option<f32>,
    },
}

/// Encode a [`NetInspectionCommand`] for the `"acacia.net"` domain.
pub fn encode_net_inspection_command(command: &NetInspectionCommand) -> Result<Vec<u8>, BinaryError> {
    typed_payload::encode(NET_INSPECTION_COMMAND_PAYLOAD, command)
}

/// [`InspectionProvider`] serving the `"acacia.net"` domain.
pub struct NetInspectionProvider;

/// Constructs a boxed [`NetInspectionProvider`].
pub fn net_inspection_provider() -> Box<dyn InspectionProvider> {
    Box::new(NetInspectionProvider)
}

impl InspectionProvider for NetInspectionProvider {
    fn domain(&self) -> &str {
        NET_INSPECTION_DOMAIN
    }

    fn capture(&self, world: &World, _query: &[u8]) -> Result<Vec<InspectionRecord>, InspectionProviderError> {
        let mut snapshot = NetInspection::default();
        if let Some(session) = world.get_resource::<NetSession>() {
            let status = session.status();
            snapshot.has_session = true;
            snapshot.session_role = status.role.into();
            snapshot.session_state = status.state.into();
            snapshot.generation = status.generation.value();
            snapshot.connected_peers = session.connections().len() as u64;
            snapshot.engine_events_dropped = session.engine_events_dropped();
            let conditions = NetSession::simulated_conditions(world);
            snapshot.link_conditions = NetLinkConditionsSnapshot {
                latency_ms: conditions.latency.as_millis() as u32,
                jitter_ms: conditions.jitter.as_millis() as u32,
                loss_percent: conditions.loss_percent,
            };
            snapshot.connections = session.connection_records().into_iter().map(Into::into).collect();
            snapshot.stats = Some(session.stats().into());
        }
        #[cfg(feature = "replication")]
        if let Some(val) = world.get_resource::<crate::authority::ValidationStats>() {
            snapshot.validation = Some(NetValidationStatsSnapshot {
                passes: val.passes,
                owned_entities_seen: val.owned_entities_seen,
                validator_invocations: val.validator_invocations,
                missing_components: val.missing_components,
                baselines_seeded: val.baselines_seeded,
                accepted: val.accepted,
                clamped: val.clamped,
                rejected: val.rejected,
            });
        }

        if !snapshot.has_session && snapshot.validation.is_none() {
            return Ok(Vec::new());
        }
        let payload = typed_payload::encode(NET_INSPECTION_PAYLOAD, &snapshot)?;
        Ok(vec![InspectionRecord {
            identity: identity(Uuid::nil(), None),
            payload,
        }])
    }

    fn command(&self, world: &mut World, command: &[u8]) -> Result<Vec<InspectionRecord>, InspectionProviderError> {
        let NetInspectionCommand::SetLinkConditions {
            latency_ms,
            jitter_ms,
            loss_percent,
        } = typed_payload::decode(NET_INSPECTION_COMMAND_PAYLOAD, command)
            .map_err(|error| InspectionProviderError::InvalidCommand(Box::new(error)))?;
        NetSession::conditioned(world)
            .map_err(|error| InspectionProviderError::Domain(Box::new(error)))?
            .ok_or_else(|| InspectionProviderError::MissingState("the network session is not running".to_owned()))?
            .with(latency_ms, jitter_ms, loss_percent)
            .map_err(|error| InspectionProviderError::InvalidCommand(Box::new(error)))?
            .simulate(world)
            .map_err(|error| InspectionProviderError::Domain(Box::new(error)))?;
        self.capture(world, &[])
    }
}

#[cfg(test)]
#[path = "tests/inspection.rs"]
mod tests;
