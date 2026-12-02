//! Runtime inspection provider for networking (`"acacia.net"` domain).

use acacia_binary::typed_payload;
use acacia_ecs::World;
use acacia_inspection::{InspectionProvider, InspectionRecord, identity};
#[cfg(not(target_arch = "wasm32"))]
use acacia_inspection::{InspectionProviderFactory, LINKED_INSPECTION_PROVIDERS};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::core::net::{NetStats, NetworkSession, SessionRole, SessionState};

/// Inspection domain registered for networking runtime statistics.
pub const NET_INSPECTION_DOMAIN: &str = "acacia.net";

/// Typed-payload schema tag for [`NetInspection`].
pub const NET_INSPECTION_PAYLOAD: &str = "acacia.net.inspection.summary";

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

/// Serializable snapshot mirroring [`crate::prediction::PredictionStats`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetPredictionStatsSnapshot {
    pub inputs_produced: u64,
    pub inputs_sent: u64,
    pub input_send_failures: u64,
    pub snapshots_received: u64,
    pub reconciliations: u64,
    pub confirmed_inputs_dropped: u64,
    pub inputs_replayed: u64,
    pub disconnect_clears: u64,
    pub server_inputs_received: u64,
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

/// Combined network, prediction, and authority validation inspection payload.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetInspection {
    pub has_session: bool,
    pub session_role: NetSessionRoleSnapshot,
    pub session_state: NetSessionStateSnapshot,
    pub generation: u64,
    pub connected_peers: u64,
    pub engine_events_dropped: u64,
    pub stats: Option<NetStatsSnapshot>,
    pub prediction: Option<NetPredictionStatsSnapshot>,
    pub validation: Option<NetValidationStatsSnapshot>,
}

/// Decode a [`NetInspection`] payload emitted on `"acacia.net"`.
pub fn decode_net_inspection(payload: &[u8]) -> Result<NetInspection, String> {
    typed_payload::decode(NET_INSPECTION_PAYLOAD, payload).map_err(|err| err.to_string())
}

/// [`InspectionProvider`] serving the `"acacia.net"` domain.
pub struct NetInspectionProvider;

/// Constructs a boxed [`NetInspectionProvider`].
pub fn net_inspection_provider() -> Box<dyn InspectionProvider> {
    Box::new(NetInspectionProvider)
}

#[cfg(not(target_arch = "wasm32"))]
#[acacia_inspection::linkme::distributed_slice(LINKED_INSPECTION_PROVIDERS)]
#[linkme(crate = acacia_inspection::linkme)]
static LINKED_NET_INSPECTION: InspectionProviderFactory = InspectionProviderFactory(net_inspection_provider);

impl InspectionProvider for NetInspectionProvider {
    fn domain(&self) -> &str {
        NET_INSPECTION_DOMAIN
    }

    fn capture(&self, world: &World, _query: &[u8]) -> Result<Vec<InspectionRecord>, String> {
        let mut snapshot = NetInspection::default();
        if let Some(session) = world.get_resource::<NetworkSession>() {
            let status = session.status();
            snapshot.has_session = true;
            snapshot.session_role = status.role.into();
            snapshot.session_state = status.state.into();
            snapshot.generation = status.generation.0;
            snapshot.connected_peers = session.connections().len() as u64;
            snapshot.engine_events_dropped = session.engine_events_dropped();
            snapshot.stats = Some(session.stats().into());
        }
        #[cfg(feature = "prediction")]
        if let Some(pred) = world.get_resource::<crate::prediction::PredictionStats>() {
            snapshot.prediction = Some(NetPredictionStatsSnapshot {
                inputs_produced: pred.inputs_produced,
                inputs_sent: pred.inputs_sent,
                input_send_failures: pred.input_send_failures,
                snapshots_received: pred.snapshots_received,
                reconciliations: pred.reconciliations,
                confirmed_inputs_dropped: pred.confirmed_inputs_dropped,
                inputs_replayed: pred.inputs_replayed,
                disconnect_clears: pred.disconnect_clears,
                server_inputs_received: pred.server_inputs_received,
            });
        }
        #[cfg(feature = "authority")]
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

        if !snapshot.has_session && snapshot.prediction.is_none() && snapshot.validation.is_none() {
            return Ok(Vec::new());
        }
        let payload = typed_payload::encode(NET_INSPECTION_PAYLOAD, &snapshot).map_err(|err| err.to_string())?;
        Ok(vec![InspectionRecord {
            identity: identity(Uuid::nil(), None),
            payload,
        }])
    }
}

#[cfg(test)]
mod tests {
    use acacia_app::App;
    use acacia_inspection::{InspectionRegistry, InspectionRequest, PlaySessionId};

    use super::*;
    use crate::NetPlugin;

    #[test]
    fn linked_net_provider_snapshots_session_prediction_and_validation_stats() {
        let registry = InspectionRegistry::from_linked();
        assert!(registry.domains().contains(&NET_INSPECTION_DOMAIN));

        let mut app = App::new();
        app.add_plugins(acacia_app::MinimalPlugins);
        app.add_plugin(NetPlugin::new());

        #[cfg(feature = "prediction")]
        app.add_resource(crate::prediction::PredictionStats {
            inputs_produced: 11,
            inputs_sent: 10,
            reconciliations: 2,
            ..Default::default()
        });
        #[cfg(feature = "authority")]
        app.add_resource(crate::authority::ValidationStats {
            passes: 7,
            clamped: 3,
            rejected: 1,
            ..Default::default()
        });

        let session = PlaySessionId::fresh();
        let reply = registry
            .answer_capture(
                Some(session),
                4,
                InspectionRequest {
                    session,
                    domain: NET_INSPECTION_DOMAIN.to_owned(),
                    query: Vec::new(),
                },
                &app.world,
            )
            .expect("net capture succeeds");
        let snapshot = decode_net_inspection(&reply.records[0].payload).unwrap();
        assert!(snapshot.has_session);
        assert_eq!(snapshot.session_role, NetSessionRoleSnapshot::Offline);
        assert_eq!(snapshot.session_state, NetSessionStateSnapshot::Stopped);
        assert!(snapshot.stats.is_some());

        #[cfg(feature = "prediction")]
        {
            let pred = snapshot.prediction.as_ref().expect("prediction stats present");
            assert_eq!(pred.inputs_produced, 11);
            assert_eq!(pred.inputs_sent, 10);
            assert_eq!(pred.reconciliations, 2);
        }
        #[cfg(feature = "authority")]
        {
            let val = snapshot.validation.as_ref().expect("validation stats present");
            assert_eq!(val.passes, 7);
            assert_eq!(val.clamped, 3);
            assert_eq!(val.rejected, 1);
        }
    }
}
