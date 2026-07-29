use std::fmt;

use acacia_core::Entity;
use acacia_net::{ChannelKind, ConnectionId};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NetworkHealthProjection {
    pub current: u32,
    pub maximum: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NetworkStateProjection {
    pub server_entity_count: u32,
    pub client_entity_count: u32,
    pub server_registry_count: usize,
    pub client_peer_count: usize,
    pub client_mapping_count: usize,
    pub client_peer: Option<ConnectionId>,
    pub mapped_network_id: Option<u64>,
    pub mapped_client_entity: Option<Entity>,
    pub health: Option<NetworkHealthProjection>,
    pub client_last_received_tick: u32,
    pub client_last_acked_tick: u32,
    pub server_pending_records: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppliedReplicationEntryProjection {
    pub network_id: u64,
    pub component_type_id: u64,
    pub full_snapshot: bool,
    pub payload_bytes: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppliedComponentRemovalProjection {
    pub network_id: u64,
    pub component_type_id: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppliedReplicationMessageProjection {
    pub source: ConnectionId,
    pub channel: ChannelKind,
    pub tick: u32,
    pub spawns: Vec<u64>,
    pub despawns: Vec<u64>,
    pub removals: Vec<AppliedComponentRemovalProjection>,
    pub entries: Vec<AppliedReplicationEntryProjection>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OnePumpReplicationObservation {
    pub ordered_pump_pairs: u32,
    pub state: NetworkStateProjection,
    pub applied_messages: Vec<AppliedReplicationMessageProjection>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExpectedOnePumpReplication {
    pub health: NetworkHealthProjection,
    pub health_component_type_id: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MalformedPacketCounterObservation {
    pub ordered_pump_pairs: u32,
    pub before: NetworkStateProjection,
    pub after: NetworkStateProjection,
    pub typed_decode_errors_before: u64,
    pub typed_decode_errors_after: u64,
    pub applied_messages: Vec<AppliedReplicationMessageProjection>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NetworkOracleError {
    violations: Vec<String>,
}

impl NetworkOracleError {
    #[must_use]
    pub fn violations(&self) -> &[String] {
        &self.violations
    }
}

impl fmt::Display for NetworkOracleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.violations.join("; "))
    }
}

impl std::error::Error for NetworkOracleError {}

pub fn qualify_one_pump_replication(
    observation: &OnePumpReplicationObservation,
    expected: ExpectedOnePumpReplication,
) -> Result<(), NetworkOracleError> {
    let mut violations = Vec::new();
    let state = &observation.state;

    require_equal(
        &mut violations,
        "ordered mutation pump pairs",
        observation.ordered_pump_pairs,
        1_u32,
    );
    require_equal(
        &mut violations,
        "server entity count",
        state.server_entity_count,
        1_u32,
    );
    require_equal(
        &mut violations,
        "client entity count",
        state.client_entity_count,
        1_u32,
    );
    require_equal(
        &mut violations,
        "server registry count",
        state.server_registry_count,
        1_usize,
    );
    require_equal(
        &mut violations,
        "client peer count",
        state.client_peer_count,
        1_usize,
    );
    require_equal(
        &mut violations,
        "client mapping count",
        state.client_mapping_count,
        1_usize,
    );
    if state.client_peer.is_none() {
        violations.push("client peer is absent".to_owned());
    }
    if state.mapped_network_id.is_none() {
        violations.push("mapped network identity is absent".to_owned());
    }
    if state.mapped_client_entity.is_none() {
        violations.push("mapped client entity is absent".to_owned());
    }
    require_equal(
        &mut violations,
        "client health projection",
        state.health,
        Some(expected.health),
    );
    if state.client_last_received_tick == 0 {
        violations.push("client received tick did not advance".to_owned());
    }
    require_equal(
        &mut violations,
        "client acknowledged tick",
        state.client_last_acked_tick,
        state.client_last_received_tick,
    );
    require_equal(
        &mut violations,
        "server pending records after the client acknowledgement was queued",
        state.server_pending_records,
        1_usize,
    );

    require_equal(
        &mut violations,
        "applied replication message count",
        observation.applied_messages.len(),
        1_usize,
    );
    if let Some(message) = observation.applied_messages.first() {
        require_equal(
            &mut violations,
            "applied message source",
            Some(message.source),
            state.client_peer,
        );
        require_equal(
            &mut violations,
            "applied message channel",
            message.channel,
            ChannelKind::ReliableOrdered,
        );
        require_equal(
            &mut violations,
            "applied message tick",
            message.tick,
            state.client_last_received_tick,
        );
        require_empty(&mut violations, "applied message spawns", &message.spawns);
        require_empty(
            &mut violations,
            "applied message despawns",
            &message.despawns,
        );
        require_empty(
            &mut violations,
            "applied message component removals",
            &message.removals,
        );
        require_equal(
            &mut violations,
            "applied replication entry count",
            message.entries.len(),
            1_usize,
        );
        if let Some(entry) = message.entries.first() {
            require_equal(
                &mut violations,
                "applied entry network identity",
                Some(entry.network_id),
                state.mapped_network_id,
            );
            require_equal(
                &mut violations,
                "applied entry component type",
                entry.component_type_id,
                expected.health_component_type_id,
            );
            require_equal(
                &mut violations,
                "applied entry is a delta",
                entry.full_snapshot,
                false,
            );
            if entry.payload_bytes == 0 {
                violations.push("applied entry payload is empty".to_owned());
            }
        }
    }

    finish(violations)
}

pub fn qualify_malformed_packet_counter_atomicity(
    observation: &MalformedPacketCounterObservation,
) -> Result<(), NetworkOracleError> {
    let mut violations = Vec::new();
    require_equal(
        &mut violations,
        "ordered malformed-packet pump pairs",
        observation.ordered_pump_pairs,
        1_u32,
    );
    let expected_decode_errors = observation
        .typed_decode_errors_before
        .checked_add(1)
        .unwrap_or_else(|| {
            violations.push("typed decode error counter overflowed".to_owned());
            observation.typed_decode_errors_before
        });
    require_equal(
        &mut violations,
        "typed decode error counter",
        observation.typed_decode_errors_after,
        expected_decode_errors,
    );
    require_equal(
        &mut violations,
        "network state after malformed payload",
        &observation.after,
        &observation.before,
    );
    require_empty(
        &mut violations,
        "applied messages after malformed payload",
        &observation.applied_messages,
    );
    finish(violations)
}

fn require_equal<T>(violations: &mut Vec<String>, label: &str, actual: T, expected: T)
where
    T: fmt::Debug + PartialEq,
{
    if actual != expected {
        violations.push(format!(
            "{label} differs: expected {expected:?}, observed {actual:?}"
        ));
    }
}

fn require_empty<T>(violations: &mut Vec<String>, label: &str, values: &[T]) {
    if !values.is_empty() {
        violations.push(format!(
            "{label} contains {} unrelated item(s)",
            values.len()
        ));
    }
}

fn finish(violations: Vec<String>) -> Result<(), NetworkOracleError> {
    if violations.is_empty() {
        Ok(())
    } else {
        Err(NetworkOracleError { violations })
    }
}
