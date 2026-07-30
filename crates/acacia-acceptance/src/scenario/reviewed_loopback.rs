use std::collections::BTreeSet;

use acacia_net::ChannelKind;

use crate::{
    AcceptanceWorld, AppliedReplicationMessageProjection, NetworkHealthProjection, ObservationId,
    ObservationUnit, ObservationValue, ObservedObservation, OnePumpReplicationObservation,
};

const SCENARIO_ID: &str = "runtime-network-loopback-replication-001";
const INITIAL_HEALTH: NetworkHealthProjection = NetworkHealthProjection {
    current: 100,
    maximum: 100,
};
const CHANGED_HEALTH: NetworkHealthProjection = NetworkHealthProjection {
    current: 50,
    maximum: 100,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedLoopbackAssertion {
    EntityMapping,
    Health,
    UnrelatedAppliedMessages,
}

#[derive(Debug, Default)]
pub(crate) struct ReviewedLoopbackDriver {
    prepared: bool,
    health_component_type_id: Option<u64>,
    observation: Option<OnePumpReplicationObservation>,
    recorded: BTreeSet<String>,
}

impl AcceptanceWorld {
    pub fn prepare_reviewed_loopback_replication(&mut self) -> Result<(), String> {
        if self.scope.plan().scenario_id().as_str() != SCENARIO_ID {
            return Err(format!(
                "reviewed loopback binding does not own scenario `{}`",
                self.scope.plan().scenario_id()
            ));
        }
        if self.reviewed_loopback.prepared {
            return Err("reviewed loopback Given executed more than once".to_owned());
        }
        self.scope.install_constructed_workspace()?;
        self.scope
            .loopback()?
            .start_health_replication(INITIAL_HEALTH)?;
        self.reviewed_loopback.prepared = true;
        Ok(())
    }

    pub fn execute_reviewed_loopback_replication(&mut self) -> Result<(), String> {
        if !self.reviewed_loopback.prepared {
            return Err("reviewed loopback When ran before Given".to_owned());
        }
        if self.reviewed_loopback.observation.is_some() {
            return Err("reviewed loopback When executed more than once".to_owned());
        }
        let (health_component_type_id, observation) = {
            let mut session = self.scope.loopback()?.replication_mut()?;
            (
                session.health_component_type_id(),
                session.replicate_health_once(CHANGED_HEALTH.current)?,
            )
        };
        self.reviewed_loopback.health_component_type_id = Some(health_component_type_id);
        self.reviewed_loopback.observation = Some(observation);
        Ok(())
    }

    pub fn record_reviewed_loopback_replication(
        &mut self,
        assertion: ReviewedLoopbackAssertion,
    ) -> Result<(), String> {
        match assertion {
            ReviewedLoopbackAssertion::EntityMapping => {
                let value = self.loopback_observation()?.state.client_mapping_count as u64;
                self.record_loopback_observation(
                    "client.entity-mapping-count",
                    ObservationUnit::Count,
                    ObservationValue::U64(value),
                )
            }
            ReviewedLoopbackAssertion::Health => {
                let value = self.loopback_observation()?.state.health.map_or_else(
                    || "absent".to_owned(),
                    |health| format!("current={}; maximum={}", health.current, health.maximum),
                );
                self.record_loopback_observation(
                    "client.health",
                    ObservationUnit::Unitless,
                    ObservationValue::Text(value),
                )
            }
            ReviewedLoopbackAssertion::UnrelatedAppliedMessages => {
                let type_id = self
                    .reviewed_loopback
                    .health_component_type_id
                    .ok_or_else(|| {
                        "reviewed loopback Health component identity was not captured".to_owned()
                    })?;
                let value = unrelated_applied_message_count(self.loopback_observation()?, type_id);
                self.record_loopback_observation(
                    "client.unrelated-applied-message-count",
                    ObservationUnit::Count,
                    ObservationValue::U64(value),
                )
            }
        }
    }

    fn loopback_observation(&self) -> Result<&OnePumpReplicationObservation, String> {
        self.reviewed_loopback
            .observation
            .as_ref()
            .ok_or_else(|| "reviewed loopback Then ran before When".to_owned())
    }

    fn record_loopback_observation(
        &mut self,
        id: &str,
        unit: ObservationUnit,
        value: ObservationValue,
    ) -> Result<(), String> {
        if !self.reviewed_loopback.recorded.insert(id.to_owned()) {
            return Err(format!(
                "reviewed loopback observation `{id}` was recorded more than once"
            ));
        }
        self.scope.record_observation(ObservedObservation::new(
            ObservationId::parse(id).map_err(|error| error.to_string())?,
            unit,
            value,
        ))
    }
}

fn unrelated_applied_message_count(
    observation: &OnePumpReplicationObservation,
    health_component_type_id: u64,
) -> u64 {
    let mut retained_expected_delta = false;
    observation
        .applied_messages
        .iter()
        .filter(|message| {
            if !retained_expected_delta
                && is_expected_health_delta(message, observation, health_component_type_id)
            {
                retained_expected_delta = true;
                false
            } else {
                true
            }
        })
        .count() as u64
}

fn is_expected_health_delta(
    message: &AppliedReplicationMessageProjection,
    observation: &OnePumpReplicationObservation,
    health_component_type_id: u64,
) -> bool {
    let state = &observation.state;
    Some(message.source) == state.client_peer
        && message.channel == ChannelKind::ReliableOrdered
        && message.tick == state.client_last_received_tick
        && message.spawns.is_empty()
        && message.despawns.is_empty()
        && message.removals.is_empty()
        && matches!(
            message.entries.as_slice(),
            [entry]
                if Some(entry.network_id) == state.mapped_network_id
                    && entry.component_type_id == health_component_type_id
                    && !entry.full_snapshot
                    && entry.payload_bytes > 0
        )
}
