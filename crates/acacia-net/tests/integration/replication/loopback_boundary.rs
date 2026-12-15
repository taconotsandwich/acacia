use acacia_app::App;
use acacia_core::{Entity, Resource};
use acacia_ecs::{Component, Phase, World};
use acacia_net::core::plugin::TransportChoice;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::replication::{
    AppliedMessage, ClientAckCursor, NetworkEntityMappings, NetworkEntityRegistry, Replicated as ReplicatedTrait,
    ReplicationAcks, ReplicationApplied, ReplicationMessage, ReplicationPlugin,
};
use acacia_net::{ChannelKind, ConnectionId, NetMessage, NetPlugin, NetworkSession, Replicated, SessionState};
use serde::{Deserialize, Serialize};

use super::support::addr;

const SERVER_PORT: u16 = 41_100;
const CLIENT_PORT: u16 = 41_101;
const CAPTURE_SET: &str = "loopback_boundary_capture";

#[derive(Clone, Debug, Eq, PartialEq, Component, Replicated, Serialize, Deserialize)]
struct BoundaryHealth {
    current: u32,
    maximum: u32,
}

#[derive(Default)]
struct CapturedApplied {
    messages: Vec<AppliedMessage>,
}

impl Resource for CapturedApplied {}

#[derive(Clone, Debug, Eq, PartialEq)]
struct BoundaryProjection {
    server_entities: u32,
    client_entities: u32,
    server_registry_len: usize,
    client_peer_count: usize,
    client_mapping_count: usize,
    client_peer: Option<ConnectionId>,
    mapped_network_id: Option<u64>,
    mapped_client_entity: Option<Entity>,
    health: Option<BoundaryHealth>,
    client_last_received_tick: u32,
    client_last_acked_tick: u32,
    server_pending_records: usize,
}

struct BoundaryPair {
    _fabric: LoopbackFabric,
    server: App,
    client: App,
    server_entity: Entity,
    client_connection: ConnectionId,
}

fn capture_applied_messages(world: &mut World) {
    let messages = world
        .get_resource::<ReplicationApplied>()
        .map(|applied| applied.messages.clone())
        .unwrap_or_default();
    world.resource_mut::<CapturedApplied>().messages = messages;
}

impl BoundaryPair {
    fn open(fabric: LoopbackFabric, server_port: u16, client_port: u16, initial: BoundaryHealth) -> Self {
        let mut server = App::new();
        let server_net = NetPlugin::new()
            .transport(TransportChoice::Loopback {
                fabric: fabric.clone(),
                local: addr(server_port),
            })
            .same_thread();
        let server_rep = ReplicationPlugin::server(&server_net);
        server_rep.replicate::<BoundaryHealth>();
        server.add_plugin(server_net);
        server.add_plugin(server_rep);
        server
            .world
            .resource::<NetworkSession>()
            .start_server(addr(server_port))
            .expect("start loopback replication server");
        server.run_once();

        let server_entity = server.world.spawn();
        server.world.insert(server_entity, initial);

        let mut client = App::new();
        let client_net = NetPlugin::new()
            .transport(TransportChoice::Loopback {
                fabric: fabric.clone(),
                local: addr(client_port),
            })
            .same_thread();
        let client_rep = ReplicationPlugin::client(&client_net);
        client_rep.replicate::<BoundaryHealth>();
        client.add_plugin(client_net);
        client.add_plugin(client_rep);
        client.world.insert_resource(CapturedApplied::default());
        client.add_exclusive_system_to_set(Phase::Update, CAPTURE_SET, capture_applied_messages);
        client
            .schedule
            .configure_set_order(Phase::Update, "net_sync", CAPTURE_SET);
        client.run_once();

        let client_connection = client
            .world
            .resource::<NetworkSession>()
            .connect(addr(server_port))
            .expect("dial loopback replication server");

        Self {
            _fabric: fabric,
            server,
            client,
            server_entity,
            client_connection,
        }
    }

    fn pump_ordered_pair(&mut self) {
        self.server.update();
        self.client.update();
    }

    fn applied_messages(&self) -> Vec<AppliedMessage> {
        self.client.world.resource::<CapturedApplied>().messages.clone()
    }

    fn state_projection(&self) -> BoundaryProjection {
        let registry = self.server.world.resource::<NetworkEntityRegistry>();
        let network_id = registry.id_for(self.server_entity);
        let mappings = self.client.world.resource::<NetworkEntityMappings>();
        let peers = mappings.peers();
        let mapping_count = peers.iter().map(|peer| mappings.pairs(*peer).len()).sum();
        let client_peer = peers.first().copied();
        let mapped_client_entity = client_peer
            .zip(network_id)
            .and_then(|(peer, id)| mappings.resolve(peer, id));
        let health = mapped_client_entity
            .and_then(|entity| self.client.world.get_component::<BoundaryHealth>(entity))
            .map(|health| (*health).clone());
        let cursor = self.client.world.resource::<ClientAckCursor>();
        let server_connections = self.server.world.resource::<NetworkSession>().connections();
        let acks = self.server.world.resource::<ReplicationAcks>();
        let server_pending_records = server_connections
            .first()
            .and_then(|conn| acks.get(*conn))
            .map_or(0, |state| state.pending_records().len());

        BoundaryProjection {
            server_entities: self.server.world.alive_count(),
            client_entities: self.client.world.alive_count(),
            server_registry_len: registry.len(),
            client_peer_count: peers.len(),
            client_mapping_count: mapping_count,
            client_peer,
            mapped_network_id: network_id.map(|id| id.value()),
            mapped_client_entity,
            health,
            client_last_received_tick: cursor.last_received_tick,
            client_last_acked_tick: cursor.last_acked_tick,
            server_pending_records,
        }
    }

    fn establish_acknowledged_baseline(&mut self, expected: &BoundaryHealth) {
        // Pair 1 processes the dial request; neither side is Connected yet.
        self.pump_ordered_pair();
        let projection = self.state_projection();
        assert!(self.server.world.resource::<NetworkSession>().connections().is_empty());
        {
            let client_net = self.client.world.resource::<NetworkSession>();
            assert!(client_net.connections().is_empty());
            assert!(client_net.authoritative_client_id().is_none());
            assert_eq!(client_net.status().state, SessionState::Connecting);
        }
        assert_eq!(projection.client_mapping_count, 0);
        assert_eq!(projection.client_entities, 0);

        // Pair 2 delivers the server accept and initial full entity snapshot.
        self.pump_ordered_pair();
        let projection = self.state_projection();
        assert_eq!(projection.server_entities, 1);
        assert_eq!(projection.client_entities, 1);
        assert_eq!(projection.server_registry_len, 1);
        assert_eq!(projection.client_peer_count, 1);
        assert_eq!(projection.client_mapping_count, 1);
        assert_eq!(projection.client_peer, Some(self.client_connection));
        assert!(projection.mapped_network_id.is_some());
        assert!(projection.mapped_client_entity.is_some());
        assert_eq!(projection.health.as_ref(), Some(expected));
        assert_ne!(projection.client_last_received_tick, 0);
        assert_eq!(projection.client_last_acked_tick, projection.client_last_received_tick);
        assert_eq!(projection.server_pending_records, 1);

        let messages = self.applied_messages();
        assert_eq!(messages.len(), 1);
        let msg = &messages[0];
        assert_eq!(msg.channel, ChannelKind::ReliableOrdered);
        assert_eq!(
            msg.message.spawns.iter().map(|id| id.value()).collect::<Vec<_>>(),
            projection.mapped_network_id.into_iter().collect::<Vec<_>>()
        );
        assert!(msg.message.despawns.is_empty());
        assert!(msg.message.removals.is_empty());
        assert_eq!(msg.message.entries.len(), 1);
        let entry = &msg.message.entries[0];
        assert_eq!(Some(entry.entity.value()), projection.mapped_network_id);
        assert_eq!(entry.type_id, BoundaryHealth::wire_id().value());
        assert!(entry.full);
        assert!(!entry.payload.is_empty());

        // Pair 3 delivers the client ack to the server, clearing pending records.
        self.pump_ordered_pair();
        let projection = self.state_projection();
        assert_eq!(projection.server_pending_records, 0);
        assert_eq!(projection.client_mapping_count, 1);
        assert_eq!(projection.health.as_ref(), Some(expected));
        assert!(self.applied_messages().is_empty());
    }
}

#[test]
fn loopback_peers_establish_the_baseline_in_three_exact_pairs() {
    let expected = BoundaryHealth {
        current: 100,
        maximum: 100,
    };
    let mut pair = BoundaryPair::open(LoopbackFabric::new(), SERVER_PORT, CLIENT_PORT, expected.clone());
    pair.establish_acknowledged_baseline(&expected);
    pair.client.shutdown().expect("shutdown loopback client");
    pair.server.shutdown().expect("shutdown loopback server");
}

#[test]
fn isolated_loopback_fabrics_share_identical_local_ports() {
    let first_health = BoundaryHealth {
        current: 100,
        maximum: 100,
    };
    let second_health = BoundaryHealth {
        current: 250,
        maximum: 300,
    };
    let mut first = BoundaryPair::open(LoopbackFabric::new(), SERVER_PORT, CLIENT_PORT, first_health.clone());
    let mut second = BoundaryPair::open(LoopbackFabric::new(), SERVER_PORT, CLIENT_PORT, second_health.clone());

    first.establish_acknowledged_baseline(&first_health);
    second.establish_acknowledged_baseline(&second_health);

    let first_state = first.state_projection();
    let second_state = second.state_projection();
    assert_eq!(first_state.client_mapping_count, 1);
    assert_eq!(first_state.client_entities, 1);
    assert_eq!(first_state.health, Some(first_health));
    assert_eq!(second_state.client_mapping_count, 1);
    assert_eq!(second_state.client_entities, 1);
    assert_eq!(second_state.health, Some(second_health));
}

#[test]
fn one_ordered_loopback_pair_applies_one_exact_health_delta() {
    let initial = BoundaryHealth {
        current: 100,
        maximum: 100,
    };
    let mut pair = BoundaryPair::open(LoopbackFabric::new(), SERVER_PORT, CLIENT_PORT, initial.clone());
    pair.establish_acknowledged_baseline(&initial);
    let baseline_tick = pair.state_projection().client_last_received_tick;

    pair.server
        .world
        .get_component_mut::<BoundaryHealth>(pair.server_entity)
        .expect("server BoundaryHealth")
        .current = 50;
    pair.pump_ordered_pair();

    let state = pair.state_projection();
    assert_eq!(state.server_entities, 1);
    assert_eq!(state.client_entities, 1);
    assert_eq!(state.server_registry_len, 1);
    assert_eq!(state.client_peer_count, 1);
    assert_eq!(state.client_mapping_count, 1);
    assert!(state.client_peer.is_some());
    assert!(state.mapped_network_id.is_some());
    assert!(state.mapped_client_entity.is_some());
    assert_eq!(
        state.health,
        Some(BoundaryHealth {
            current: 50,
            maximum: 100,
        })
    );
    assert!(state.client_last_received_tick > baseline_tick);
    assert_eq!(state.client_last_acked_tick, state.client_last_received_tick);
    assert_eq!(state.server_pending_records, 1);

    let messages = pair.applied_messages();
    assert_eq!(messages.len(), 1);
    let msg = &messages[0];
    assert_eq!(Some(msg.from), state.client_peer);
    assert_eq!(msg.channel, ChannelKind::ReliableOrdered);
    assert_eq!(msg.message.tick, state.client_last_received_tick);
    assert!(msg.message.spawns.is_empty());
    assert!(msg.message.despawns.is_empty());
    assert!(msg.message.removals.is_empty());
    assert_eq!(msg.message.entries.len(), 1);
    let entry = &msg.message.entries[0];
    assert_eq!(Some(entry.entity.value()), state.mapped_network_id);
    assert_eq!(entry.type_id, BoundaryHealth::wire_id().value());
    assert!(!entry.full);
    assert!(!entry.payload.is_empty());
}

#[test]
fn malformed_replication_packet_counts_decode_error_without_mutation() {
    let initial = BoundaryHealth {
        current: 100,
        maximum: 100,
    };
    let mut pair = BoundaryPair::open(LoopbackFabric::new(), SERVER_PORT, CLIENT_PORT, initial.clone());
    pair.establish_acknowledged_baseline(&initial);

    let before = pair.state_projection();
    let decode_errors_before = pair
        .client
        .world
        .resource::<NetworkSession>()
        .stats()
        .typed_decode_errors;
    let server_conn = pair
        .server
        .world
        .resource::<NetworkSession>()
        .connections()
        .into_iter()
        .next()
        .expect("server connection for malformed injection");
    pair.server
        .world
        .resource::<NetworkSession>()
        .send_raw(
            server_conn,
            <ReplicationMessage as NetMessage>::type_id(),
            ChannelKind::ReliableOrdered,
            &[0xff],
        )
        .expect("enqueue malformed replication payload");

    pair.pump_ordered_pair();

    let after = pair.state_projection();
    let decode_errors_after = pair
        .client
        .world
        .resource::<NetworkSession>()
        .stats()
        .typed_decode_errors;
    assert_eq!(decode_errors_after, decode_errors_before + 1);
    assert_eq!(after, before);
    assert!(pair.applied_messages().is_empty());
}
