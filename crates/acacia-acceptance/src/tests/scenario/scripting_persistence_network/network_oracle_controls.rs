use acacia_core::Entity;
use acacia_net::{ChannelKind, ConnectionId};

use crate::scenario::{
    AppliedReplicationEntryProjection, AppliedReplicationMessageProjection,
    ExpectedOnePumpReplication, MalformedPacketCounterObservation, NetworkHealthProjection,
    NetworkStateProjection, OnePumpReplicationObservation,
    qualify_malformed_packet_counter_atomicity, qualify_one_pump_replication,
};

const NETWORK_ID: u64 = 11;
const HEALTH_TYPE_ID: u64 = 0x51;

fn expected() -> ExpectedOnePumpReplication {
    ExpectedOnePumpReplication {
        health: NetworkHealthProjection {
            current: 50,
            maximum: 100,
        },
        health_component_type_id: HEALTH_TYPE_ID,
    }
}

fn state() -> NetworkStateProjection {
    NetworkStateProjection {
        server_entity_count: 1,
        client_entity_count: 1,
        server_registry_count: 1,
        client_peer_count: 1,
        client_mapping_count: 1,
        client_peer: Some(ConnectionId(7)),
        mapped_network_id: Some(NETWORK_ID),
        mapped_client_entity: Some(Entity::new(3, 1)),
        health: Some(expected().health),
        client_last_received_tick: 9,
        client_last_acked_tick: 9,
        server_pending_records: 1,
    }
}

fn message() -> AppliedReplicationMessageProjection {
    AppliedReplicationMessageProjection {
        source: ConnectionId(7),
        channel: ChannelKind::ReliableOrdered,
        tick: 9,
        spawns: Vec::new(),
        despawns: Vec::new(),
        removals: Vec::new(),
        entries: vec![AppliedReplicationEntryProjection {
            network_id: NETWORK_ID,
            component_type_id: HEALTH_TYPE_ID,
            full_snapshot: false,
            payload_bytes: 5,
        }],
    }
}

fn observation() -> OnePumpReplicationObservation {
    OnePumpReplicationObservation {
        ordered_pump_pairs: 1,
        state: state(),
        applied_messages: vec![message()],
    }
}

#[test]
fn one_pump_oracle_rejects_wrong_health_and_mapping_cardinality() {
    let mut observation = observation();
    observation.state.health = Some(NetworkHealthProjection {
        current: 49,
        maximum: 100,
    });
    observation.state.client_mapping_count = 2;

    let error = qualify_one_pump_replication(&observation, expected()).unwrap_err();

    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("client health projection"))
    );
    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("client mapping count"))
    );
}

#[test]
fn one_pump_oracle_rejects_unrelated_messages_and_structural_traffic() {
    let mut extra_message = observation();
    extra_message.applied_messages.push(message());
    let error = qualify_one_pump_replication(&extra_message, expected()).unwrap_err();
    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("message count"))
    );

    let mut structural = observation();
    structural.applied_messages[0].spawns.push(NETWORK_ID);
    let error = qualify_one_pump_replication(&structural, expected()).unwrap_err();
    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("spawns"))
    );
}

#[test]
fn one_pump_oracle_rejects_an_unrelated_component_entry() {
    let mut observation = observation();
    observation.applied_messages[0]
        .entries
        .push(AppliedReplicationEntryProjection {
            network_id: NETWORK_ID,
            component_type_id: 0x99,
            full_snapshot: false,
            payload_bytes: 1,
        });

    let error = qualify_one_pump_replication(&observation, expected()).unwrap_err();

    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("entry count"))
    );
}

#[test]
fn malformed_counter_oracle_rejects_missing_counter_and_state_mutation() {
    let before = state();
    let mut after = before.clone();
    after.health = Some(NetworkHealthProjection {
        current: 25,
        maximum: 100,
    });
    let observation = MalformedPacketCounterObservation {
        ordered_pump_pairs: 1,
        before,
        after,
        typed_decode_errors_before: 4,
        typed_decode_errors_after: 4,
        applied_messages: vec![message()],
    };

    let error = qualify_malformed_packet_counter_atomicity(&observation).unwrap_err();

    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("typed decode error counter"))
    );
    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("network state"))
    );
    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("applied messages"))
    );
}
