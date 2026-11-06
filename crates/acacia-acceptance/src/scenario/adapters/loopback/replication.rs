use std::net::SocketAddr;

use acacia_app::App;
use acacia_core::{Entity, Resource};
use acacia_ecs::{Component, Phase, World};
use acacia_net::{
    ChannelKind, NetMessage, NetPlugin, NetworkSession, Replicated, SessionState,
    core::{plugin::TransportChoice, transport::loopback::LoopbackFabric},
    replication::{
        NetworkEntityMappings, NetworkEntityRegistry, Replicated as ReplicatedTrait,
        ReplicationAcks, ReplicationApplied, ReplicationMessage, ReplicationPlugin,
    },
};
use serde::{Deserialize, Serialize};

use crate::scenario::oracles::{
    AppliedComponentRemovalProjection, AppliedReplicationEntryProjection,
    AppliedReplicationMessageProjection, MalformedPacketCounterObservation,
    NetworkHealthProjection, NetworkStateProjection, OnePumpReplicationObservation,
};

const CAPTURE_SET: &str = "acceptance_network_capture";
const SERVER_PORT: u16 = 41_100;
const CLIENT_PORT: u16 = 41_101;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LoopbackSetupTransition {
    ClientDialProcessed,
    InitialSnapshotApplied,
    BaselineAcknowledged,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LoopbackCloseStep {
    ClientAppShutdown,
    ServerAppShutdown,
    FabricDropped,
}

#[derive(Clone, Debug, Eq, PartialEq, Component, Replicated, Serialize, Deserialize)]
struct LoopbackHealth {
    current: u32,
    maximum: u32,
}

impl From<NetworkHealthProjection> for LoopbackHealth {
    fn from(value: NetworkHealthProjection) -> Self {
        Self {
            current: value.current,
            maximum: value.maximum,
        }
    }
}

impl From<&LoopbackHealth> for NetworkHealthProjection {
    fn from(value: &LoopbackHealth) -> Self {
        Self {
            current: value.current,
            maximum: value.maximum,
        }
    }
}

#[derive(Default)]
struct ReplicationCapture {
    messages: Vec<acacia_net::replication::AppliedMessage>,
}

impl Resource for ReplicationCapture {}

fn capture_applied_messages(world: &mut World) {
    let messages = world
        .get_resource::<ReplicationApplied>()
        .map(|applied| applied.messages.clone())
        .unwrap_or_default();
    world.resource_mut::<ReplicationCapture>().messages = messages;
}

pub struct LoopbackReplicationSession {
    server: Option<App>,
    client: Option<App>,
    server_entity: Entity,
    client_connection: acacia_net::ConnectionId,
    initial_health: NetworkHealthProjection,
    ordered_pump_pairs: u32,
    setup_trace: Vec<LoopbackSetupTransition>,
    action_taken: bool,
}

impl std::fmt::Debug for LoopbackReplicationSession {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LoopbackReplicationSession")
            .field("server_open", &self.server.is_some())
            .field("client_open", &self.client.is_some())
            .field("server_entity", &self.server_entity)
            .field("client_connection", &self.client_connection)
            .field("initial_health", &self.initial_health)
            .field("ordered_pump_pairs", &self.ordered_pump_pairs)
            .field("setup_trace", &self.setup_trace)
            .field("action_taken", &self.action_taken)
            .finish()
    }
}

impl LoopbackReplicationSession {
    pub(super) fn start(
        fabric: &LoopbackFabric,
        initial_health: NetworkHealthProjection,
    ) -> Result<Self, String> {
        let mut server = build_server(fabric)?;
        let server_entity = server.world.spawn();
        server
            .world
            .insert(server_entity, LoopbackHealth::from(initial_health));

        let client = build_client(fabric);
        let client_connection = client
            .world
            .resource::<NetworkSession>()
            .connect(server_address())
            .map_err(|error| format!("start loopback replication client: {error}"))?;

        let mut session = Self {
            server: Some(server),
            client: Some(client),
            server_entity,
            client_connection,
            initial_health,
            ordered_pump_pairs: 0,
            setup_trace: Vec::with_capacity(3),
            action_taken: false,
        };
        if let Err(error) = session.establish_acknowledged_baseline() {
            let mut close_trace = Vec::new();
            let shutdown = session.shutdown(&mut close_trace);
            return match shutdown {
                Ok(()) => Err(error),
                Err(shutdown_error) => Err(format!(
                    "{error}; failed to shut down rejected loopback peers: {shutdown_error}"
                )),
            };
        }
        Ok(session)
    }

    #[must_use]
    pub fn setup_trace(&self) -> &[LoopbackSetupTransition] {
        &self.setup_trace
    }

    #[must_use]
    pub const fn ordered_pump_pairs(&self) -> u32 {
        self.ordered_pump_pairs
    }

    #[must_use]
    pub fn health_component_type_id(&self) -> u64 {
        LoopbackHealth::wire_id().raw()
    }

    pub fn state_projection(&self) -> Result<NetworkStateProjection, String> {
        let server = self.server()?;
        let client = self.client()?;
        let registry = server
            .world
            .get_resource::<NetworkEntityRegistry>()
            .ok_or_else(|| "loopback server is missing NetworkEntityRegistry".to_owned())?;
        let network_id = registry.id_for(self.server_entity);
        let mappings = client
            .world
            .get_resource::<NetworkEntityMappings>()
            .ok_or_else(|| "loopback client is missing NetworkEntityMappings".to_owned())?;
        let peers = mappings.peers();
        let mapping_count = peers.iter().map(|peer| mappings.pairs(*peer).len()).sum();
        let client_peer = peers.first().copied();
        let mapped_client_entity = client_peer
            .zip(network_id)
            .and_then(|(peer, network_id)| mappings.resolve(peer, network_id));
        let health = mapped_client_entity
            .and_then(|entity| client.world.get_component::<LoopbackHealth>(entity))
            .map(|health| NetworkHealthProjection::from(&*health));
        let cursor = client
            .world
            .get_resource::<acacia_net::replication::ClientAckCursor>()
            .ok_or_else(|| "loopback client is missing ClientAckCursor".to_owned())?;
        let server_connections = server.world.resource::<NetworkSession>().connections();
        let acks = server.world.resource::<ReplicationAcks>();
        let server_pending_records = server_connections
            .first()
            .and_then(|connection| acks.get(*connection))
            .map_or(0, |state| state.pending_records().len());

        Ok(NetworkStateProjection {
            server_entity_count: server.world.alive_count(),
            client_entity_count: client.world.alive_count(),
            server_registry_count: registry.len(),
            client_peer_count: peers.len(),
            client_mapping_count: mapping_count,
            client_peer,
            mapped_network_id: network_id.map(|network_id| network_id.get()),
            mapped_client_entity,
            health,
            client_last_received_tick: cursor.last_received_tick,
            client_last_acked_tick: cursor.last_acked_tick,
            server_pending_records,
        })
    }

    pub fn replicate_health_once(
        &mut self,
        current: u32,
    ) -> Result<OnePumpReplicationObservation, String> {
        self.require_unused_action("replicate health")?;
        let server_entity = self.server_entity;
        self.server_mut()?
            .world
            .get_component_mut::<LoopbackHealth>(server_entity)
            .ok_or_else(|| "loopback server Health component disappeared".to_owned())?
            .current = current;
        let before = self.ordered_pump_pairs;
        self.pump_ordered_pair()?;
        self.action_taken = true;
        Ok(OnePumpReplicationObservation {
            ordered_pump_pairs: self.ordered_pump_pairs - before,
            state: self.state_projection()?,
            applied_messages: self.applied_messages()?,
        })
    }

    pub fn inject_malformed_replication_payload_once(
        &mut self,
        payload: &[u8],
    ) -> Result<MalformedPacketCounterObservation, String> {
        self.require_unused_action("inject malformed replication payload")?;
        if payload.is_empty() {
            return Err(
                "malformed replication injection requires a non-empty truncated payload".to_owned(),
            );
        }
        let before = self.state_projection()?;
        let typed_decode_errors_before = self.client_stats()?.typed_decode_errors;
        let server_connection = self
            .server()?
            .world
            .resource::<NetworkSession>()
            .connections()
            .into_iter()
            .next()
            .ok_or_else(|| "loopback server has no connected client".to_owned())?;
        self.server()?
            .world
            .resource::<NetworkSession>()
            .send_raw(
                server_connection,
                <ReplicationMessage as NetMessage>::type_id(),
                ChannelKind::ReliableOrdered,
                payload,
            )
            .map_err(|error| format!("enqueue malformed replication payload: {error}"))?;
        let pump_pairs_before = self.ordered_pump_pairs;
        self.pump_ordered_pair()?;
        self.action_taken = true;
        Ok(MalformedPacketCounterObservation {
            ordered_pump_pairs: self.ordered_pump_pairs - pump_pairs_before,
            before,
            after: self.state_projection()?,
            typed_decode_errors_before,
            typed_decode_errors_after: self.client_stats()?.typed_decode_errors,
            applied_messages: self.applied_messages()?,
        })
    }

    pub(super) fn shutdown(
        &mut self,
        close_trace: &mut Vec<LoopbackCloseStep>,
    ) -> Result<(), String> {
        let mut failures = Vec::new();
        if let Some(mut client) = self.client.take() {
            match client.shutdown() {
                Ok(()) => close_trace.push(LoopbackCloseStep::ClientAppShutdown),
                Err(error) => failures.push(format!("client App shutdown: {error}")),
            }
        }
        if let Some(mut server) = self.server.take() {
            match server.shutdown() {
                Ok(()) => close_trace.push(LoopbackCloseStep::ServerAppShutdown),
                Err(error) => failures.push(format!("server App shutdown: {error}")),
            }
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join("; "))
        }
    }

    fn establish_acknowledged_baseline(&mut self) -> Result<(), String> {
        self.pump_ordered_pair()?;
        self.verify_client_dial_processed()?;
        self.setup_trace
            .push(LoopbackSetupTransition::ClientDialProcessed);

        self.pump_ordered_pair()?;
        self.verify_initial_snapshot_applied()?;
        self.setup_trace
            .push(LoopbackSetupTransition::InitialSnapshotApplied);

        self.pump_ordered_pair()?;
        self.verify_baseline_acknowledged()?;
        self.setup_trace
            .push(LoopbackSetupTransition::BaselineAcknowledged);
        Ok(())
    }

    fn verify_client_dial_processed(&self) -> Result<(), String> {
        let projection = self.state_projection()?;
        let server_connections = self
            .server()?
            .world
            .resource::<NetworkSession>()
            .connections();
        let client = self.client()?;
        let client_net = client.world.resource::<NetworkSession>();
        if !server_connections.is_empty()
            || !client_net.connections().is_empty()
            || client_net.authoritative_client_id().is_some()
            || client_net.status().state != SessionState::Connecting
            || projection.client_mapping_count != 0
            || projection.client_entity_count != 0
        {
            return Err(format!(
                "loopback setup pair 1 did not stop at the processed-dial boundary: {projection:?}"
            ));
        }
        Ok(())
    }

    fn verify_initial_snapshot_applied(&self) -> Result<(), String> {
        let projection = self.state_projection()?;
        let messages = self.applied_messages()?;
        let message = messages.first();
        let entry = message.and_then(|message| message.entries.first());
        let valid = projection.server_entity_count == 1
            && projection.client_entity_count == 1
            && projection.server_registry_count == 1
            && projection.client_peer_count == 1
            && projection.client_mapping_count == 1
            && projection.client_peer == Some(self.client_connection)
            && projection.health == Some(self.initial_health)
            && projection.client_last_received_tick != 0
            && projection.client_last_acked_tick == projection.client_last_received_tick
            && projection.server_pending_records == 1
            && messages.len() == 1
            && message.is_some_and(|message| {
                message.channel == ChannelKind::ReliableOrdered
                    && message.spawns
                        == projection.mapped_network_id.into_iter().collect::<Vec<_>>()
                    && message.despawns.is_empty()
                    && message.removals.is_empty()
                    && message.entries.len() == 1
            })
            && entry.is_some_and(|entry| {
                Some(entry.network_id) == projection.mapped_network_id
                    && entry.component_type_id == LoopbackHealth::wire_id().raw()
                    && entry.full_snapshot
                    && entry.payload_bytes > 0
            });
        if !valid {
            return Err(format!(
                "loopback setup pair 2 did not apply one exact initial snapshot: \
                 state={projection:?}, messages={messages:?}"
            ));
        }
        Ok(())
    }

    fn verify_baseline_acknowledged(&self) -> Result<(), String> {
        let projection = self.state_projection()?;
        let messages = self.applied_messages()?;
        if projection.server_pending_records != 0
            || projection.client_mapping_count != 1
            || projection.health != Some(self.initial_health)
            || !messages.is_empty()
        {
            return Err(format!(
                "loopback setup pair 3 did not settle the acknowledged baseline: \
                 state={projection:?}, messages={messages:?}"
            ));
        }
        Ok(())
    }

    fn pump_ordered_pair(&mut self) -> Result<(), String> {
        self.server_mut()?.update();
        self.client_mut()?.update();
        self.ordered_pump_pairs = self
            .ordered_pump_pairs
            .checked_add(1)
            .ok_or_else(|| "loopback ordered pump pair counter overflowed".to_owned())?;
        Ok(())
    }

    fn applied_messages(&self) -> Result<Vec<AppliedReplicationMessageProjection>, String> {
        let capture = self
            .client()?
            .world
            .get_resource::<ReplicationCapture>()
            .ok_or_else(|| "loopback client is missing ReplicationCapture".to_owned())?;
        Ok(capture.messages.iter().map(project_message).collect())
    }

    fn client_stats(&self) -> Result<acacia_net::NetStats, String> {
        Ok(self.client()?.world.resource::<NetworkSession>().stats())
    }

    fn require_unused_action(&self, action: &str) -> Result<(), String> {
        if self.action_taken {
            Err(format!(
                "cannot {action}; this loopback replication session already performed its one \
                 reviewed action"
            ))
        } else {
            Ok(())
        }
    }

    fn server(&self) -> Result<&App, String> {
        self.server
            .as_ref()
            .ok_or_else(|| "loopback server App is closed".to_owned())
    }

    fn server_mut(&mut self) -> Result<&mut App, String> {
        self.server
            .as_mut()
            .ok_or_else(|| "loopback server App is closed".to_owned())
    }

    fn client(&self) -> Result<&App, String> {
        self.client
            .as_ref()
            .ok_or_else(|| "loopback client App is closed".to_owned())
    }

    fn client_mut(&mut self) -> Result<&mut App, String> {
        self.client
            .as_mut()
            .ok_or_else(|| "loopback client App is closed".to_owned())
    }
}

fn build_server(fabric: &LoopbackFabric) -> Result<App, String> {
    let mut app = App::new();
    let net = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: server_address(),
        })
        .same_thread();
    let replication = ReplicationPlugin::server(&net);
    replication.replicate::<LoopbackHealth>();
    app.add_plugin(net);
    app.add_plugin(replication);
    app.world
        .resource::<NetworkSession>()
        .start_server(server_address())
        .map_err(|error| format!("start loopback replication server: {error}"))?;
    app.run_once();
    Ok(app)
}

fn build_client(fabric: &LoopbackFabric) -> App {
    let mut app = App::new();
    let net = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: client_address(),
        })
        .same_thread();
    let replication = ReplicationPlugin::client(&net);
    replication.replicate::<LoopbackHealth>();
    app.add_plugin(net);
    app.add_plugin(replication);
    app.world.insert_resource(ReplicationCapture::default());
    app.add_exclusive_system_to_set(Phase::Update, CAPTURE_SET, capture_applied_messages);
    app.schedule
        .configure_set_order(Phase::Update, "net_sync", CAPTURE_SET);
    app.run_once();
    app
}

fn project_message(
    applied: &acacia_net::replication::AppliedMessage,
) -> AppliedReplicationMessageProjection {
    AppliedReplicationMessageProjection {
        source: applied.from,
        channel: applied.channel,
        tick: applied.message.tick,
        spawns: applied
            .message
            .spawns
            .iter()
            .map(|network_id| network_id.get())
            .collect(),
        despawns: applied
            .message
            .despawns
            .iter()
            .map(|network_id| network_id.get())
            .collect(),
        removals: applied
            .message
            .removals
            .iter()
            .map(|removal| AppliedComponentRemovalProjection {
                network_id: removal.entity.get(),
                component_type_id: removal.type_id,
            })
            .collect(),
        entries: applied
            .message
            .entries
            .iter()
            .map(|entry| AppliedReplicationEntryProjection {
                network_id: entry.entity.get(),
                component_type_id: entry.type_id,
                full_snapshot: entry.full,
                payload_bytes: entry.payload.len(),
            })
            .collect(),
    }
}

fn server_address() -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], SERVER_PORT))
}

fn client_address() -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], CLIENT_PORT))
}
