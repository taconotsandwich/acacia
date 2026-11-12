use acacia_validation::{MutationOutcome, NegativeControlId};

use super::{PersistenceResult, PersistenceScenario, ReviewedPersistenceAssertion, SaveOutcome};
use crate::{
    AcceptanceWorld, ObservationId, ObservationUnit, ObservationValue, ObservedObservation,
    ScenarioArtifactSet,
    scenario::reviewed_persistence::{
        LivePersistenceState, REVIEWED_FORMAT, REVIEWED_SCHEMA, RecordedLiveProjection,
        RecordedSlotProjection, RollbackExpectation, RollbackLoadOutcome, RollbackViolation,
        expected_inspection, qualify_rollback, reviewed_metadata,
    },
};

const REVIEWED_STATE: &str =
    "level=forest-temple; score=4200; health=87; inventory=[bronze-key,healing-herb,moon-shard]";
const REVIEWED_METADATA: &str = "character=Aria; checkpoint=forest-gate";
const REVIEWED_CONTAINER: &str =
    "ACSV format=1 schema=1 with timestamp inside the captured save-call wall-clock bounds";
const SAVE_LIVE_UNCHANGED: &str = "equals the recorded pre-save live-state projection digest";
const LOAD_LIVE_UNCHANGED: &str = "equals the recorded pre-load live-state projection digest";
const CORRUPT_SLOT_UNCHANGED: &str = "equals recorded corrupt payload digest D";
const MAXIMUM_SCHEMA_SLOT_UNCHANGED: &str = "equals recorded maximum-schema container digest D";
const INVALID_DATA_ERROR: &str = "PersistenceError::InvalidData";
const UNSUPPORTED_SCHEMA_ERROR: &str =
    "typed unsupported-schema error with actual schema version u32::MAX";

impl AcceptanceWorld {
    pub fn record_reviewed_persistence_then(
        &mut self,
        assertion: ReviewedPersistenceAssertion,
    ) -> Result<(), String> {
        let observations = self.reviewed_persistence_observations(assertion)?;
        for (id, value) in observations {
            if !self.reviewed_persistence.recorded.insert(id.to_owned()) {
                return Err(format!(
                    "reviewed persistence observation `{id}` was recorded more than once"
                ));
            }
            self.scope.record_observation(ObservedObservation::new(
                ObservationId::parse(id).map_err(|error| error.to_string())?,
                ObservationUnit::Unitless,
                ObservationValue::Text(value),
            ))?;
        }
        Ok(())
    }

    fn reviewed_persistence_observations(
        &self,
        assertion: ReviewedPersistenceAssertion,
    ) -> Result<Vec<(&'static str, String)>, String> {
        let result = self
            .reviewed_persistence
            .result
            .as_ref()
            .ok_or_else(|| "reviewed persistence Then ran before When".to_owned())?;
        match (assertion, result) {
            (
                ReviewedPersistenceAssertion::SavedArtifact,
                PersistenceResult::Save { outcome, .. },
            ) => Ok(save_observations(outcome)),
            (
                ReviewedPersistenceAssertion::SavePreservedLiveState,
                PersistenceResult::Save {
                    live_before,
                    live_after,
                    ..
                },
            ) => Ok(vec![(
                "live-state.projection-digest",
                if live_before == live_after {
                    SAVE_LIVE_UNCHANGED.to_owned()
                } else {
                    format!("live state changed from {live_before:?} to {live_after:?}")
                },
            )]),
            (
                ReviewedPersistenceAssertion::LoadedProjection,
                PersistenceResult::Load { outcome, live },
            ) => Ok(vec![(
                "live-state.typed-projection",
                if outcome.is_ok() && live == &LivePersistenceState::reviewed() {
                    REVIEWED_STATE.to_owned()
                } else {
                    format!("load outcome={outcome:?}; live={live:?}")
                },
            )]),
            (
                ReviewedPersistenceAssertion::InvalidDataError,
                PersistenceResult::Rollback(observation),
            ) => Ok(vec![(
                "load.error-class",
                if observation.load_outcome == RollbackLoadOutcome::InvalidData {
                    INVALID_DATA_ERROR.to_owned()
                } else {
                    format!("observed {:?}", observation.load_outcome)
                },
            )]),
            (
                ReviewedPersistenceAssertion::UnsupportedSchemaError,
                PersistenceResult::Rollback(observation),
            ) => Ok(vec![(
                "load.error-class",
                if observation.load_outcome
                    == (RollbackLoadOutcome::UnsupportedSchema {
                        expected: REVIEWED_SCHEMA,
                        actual: u32::MAX,
                    })
                {
                    UNSUPPORTED_SCHEMA_ERROR.to_owned()
                } else {
                    format!("observed {:?}", observation.load_outcome)
                },
            )]),
            (
                ReviewedPersistenceAssertion::FailedLoadPreservedLiveState,
                PersistenceResult::Rollback(observation),
            ) => Ok(vec![(
                "live-state.projection-digest",
                if observation.live_before == observation.live_after {
                    LOAD_LIVE_UNCHANGED.to_owned()
                } else {
                    format!(
                        "live projection changed from {:?} to {:?}",
                        observation.live_before.digest(),
                        observation.live_after.digest()
                    )
                },
            )]),
            (
                ReviewedPersistenceAssertion::FailedLoadPreservedSlot,
                PersistenceResult::Rollback(observation),
            ) => {
                let scenario = self
                    .reviewed_persistence
                    .scenario
                    .ok_or_else(|| "reviewed persistence scenario was not installed".to_owned())?;
                let expected = match scenario {
                    PersistenceScenario::CorruptRollback => CORRUPT_SLOT_UNCHANGED,
                    PersistenceScenario::UnsupportedSchemaRollback => MAXIMUM_SCHEMA_SLOT_UNCHANGED,
                    _ => {
                        return Err(format!(
                            "slot rollback assertion does not belong to {scenario:?}"
                        ));
                    }
                };
                Ok(vec![(
                    "save-slot.digest",
                    if observation.slot_before == observation.slot_after {
                        expected.to_owned()
                    } else {
                        format!(
                            "slot digest changed from {:?} to {:?}",
                            observation.slot_before.digest(),
                            observation.slot_after.digest()
                        )
                    },
                )])
            }
            (assertion, result) => Err(format!(
                "reviewed persistence assertion {assertion:?} does not belong to result {result:?}"
            )),
        }
    }

    pub(super) fn record_reviewed_persistence_controls(
        &mut self,
        scenario: PersistenceScenario,
    ) -> Result<(), String> {
        if self.reviewed_persistence.controls_recorded {
            return Err("reviewed persistence controls were recorded more than once".to_owned());
        }
        let actual = match self.reviewed_persistence.result.as_ref() {
            Some(PersistenceResult::Rollback(observation)) => observation.clone(),
            Some(result) => {
                return Err(format!(
                    "reviewed persistence controls require a rollback result, observed {result:?}"
                ));
            }
            None => {
                return Err(
                    "reviewed persistence controls ran before the rollback result was stored"
                        .to_owned(),
                );
            }
        };
        let approved_save = self.read_reviewed_save_fixture()?;
        let (controls, observation_values, expectation, expected_outcome) = match scenario {
            PersistenceScenario::CorruptRollback => (
                corrupt_controls(),
                [
                    ("load.error-class", INVALID_DATA_ERROR),
                    ("live-state.projection-digest", LOAD_LIVE_UNCHANGED),
                    ("save-slot.digest", CORRUPT_SLOT_UNCHANGED),
                ],
                RollbackExpectation::Malformed,
                RollbackLoadOutcome::InvalidData,
            ),
            PersistenceScenario::UnsupportedSchemaRollback => (
                unsupported_schema_controls(),
                [
                    ("load.error-class", UNSUPPORTED_SCHEMA_ERROR),
                    ("live-state.projection-digest", LOAD_LIVE_UNCHANGED),
                    ("save-slot.digest", MAXIMUM_SCHEMA_SLOT_UNCHANGED),
                ],
                RollbackExpectation::UnsupportedSchema {
                    expected: REVIEWED_SCHEMA,
                    actual: u32::MAX,
                },
                RollbackLoadOutcome::UnsupportedSchema {
                    expected: REVIEWED_SCHEMA,
                    actual: u32::MAX,
                },
            ),
            _ => return Ok(()),
        };
        let mut qualifier_baseline = actual;
        qualifier_baseline.load_outcome = expected_outcome;
        qualify_rollback(expectation, &qualifier_baseline).map_err(|violation| {
            format!(
                "reviewed rollback control baseline does not satisfy its own oracle: {violation:?}"
            )
        })?;
        for control in controls {
            let mut mutated = qualifier_baseline.clone();
            match control.mutation {
                RollbackMutation::AcceptsInput => {
                    mutated.load_outcome = RollbackLoadOutcome::Accepted;
                }
                RollbackMutation::CommitsLiveState => {
                    mutated.live_after =
                        RecordedLiveProjection::capture(&LivePersistenceState::reviewed());
                }
                RollbackMutation::RewritesSlot => {
                    mutated.slot_after = RecordedSlotProjection::capture(&approved_save);
                }
            }
            let detected = qualify_rollback(expectation, &mutated);
            if detected != Err(control.detected_as) {
                return Err(format!(
                    "reviewed rollback oracle detected control `{}` as {detected:?}; expected {:?}",
                    control.id, control.detected_as
                ));
            }
            let control_id =
                NegativeControlId::parse(control.id).map_err(|error| error.to_string())?;
            let observations = observation_values
                .iter()
                .map(|(id, expected)| {
                    let value = if *id == control.observation_id {
                        control.mutated_value
                    } else {
                        *expected
                    };
                    Ok(ObservedObservation::new(
                        ObservationId::parse(*id).map_err(|error| error.to_string())?,
                        ObservationUnit::Unitless,
                        ObservationValue::Text(value.to_string()),
                    ))
                })
                .collect::<Result<Vec<_>, String>>()?;
            self.scope.record_negative_control(
                &control_id,
                MutationOutcome::Caught,
                Some(observations),
                ScenarioArtifactSet::default(),
            )?;
        }
        self.reviewed_persistence.controls_recorded = true;
        Ok(())
    }
}

fn save_observations(outcome: &SaveOutcome) -> Vec<(&'static str, String)> {
    let observation = match outcome {
        SaveOutcome::Written(observation) => observation,
        SaveOutcome::Rejected(error) => {
            return vec![
                ("save.container", format!("save rejected: {error}")),
                ("save.typed-fields", format!("save rejected: {error}")),
                ("save.metadata", format!("save rejected: {error}")),
            ];
        }
    };
    let expected = expected_inspection(
        observation
            .inspection
            .as_ref()
            .map_or(0, |inspected| inspected.timestamp_unix_seconds),
    );
    let container_matches = observation.inspection.as_ref().is_ok_and(|inspected| {
        inspected.format == REVIEWED_FORMAT
            && inspected.schema == REVIEWED_SCHEMA
            && inspected.timestamp_unix_seconds >= observation.earliest_timestamp
            && inspected.timestamp_unix_seconds <= observation.latest_timestamp
            && observation.info_timestamp == inspected.timestamp_unix_seconds
            && observation.info_schema == REVIEWED_SCHEMA
    });
    let fields_match = observation
        .inspection
        .as_ref()
        .is_ok_and(|inspected| inspected.fields == expected.fields);
    let metadata_match = observation.inspection.as_ref().is_ok_and(|inspected| {
        inspected.metadata == reviewed_metadata()
            && observation.info_metadata == reviewed_metadata()
    });
    vec![
        (
            "save.container",
            if container_matches {
                REVIEWED_CONTAINER.to_owned()
            } else {
                format!("observed save container {observation:?}")
            },
        ),
        (
            "save.typed-fields",
            if fields_match {
                REVIEWED_STATE.to_owned()
            } else {
                format!("observed save fields {:?}", observation.inspection)
            },
        ),
        (
            "save.metadata",
            if metadata_match {
                REVIEWED_METADATA.to_owned()
            } else {
                format!(
                    "observed save metadata inspection={:?}; info={:?}",
                    observation.inspection, observation.info_metadata
                )
            },
        ),
    ]
}

#[derive(Clone, Copy)]
struct ControlAttempt {
    id: &'static str,
    observation_id: &'static str,
    mutated_value: &'static str,
    mutation: RollbackMutation,
    detected_as: RollbackViolation,
}

#[derive(Clone, Copy)]
enum RollbackMutation {
    AcceptsInput,
    CommitsLiveState,
    RewritesSlot,
}

fn corrupt_controls() -> [ControlAttempt; 3] {
    [
        ControlAttempt {
            id: "control.persistence-corrupt-rollback.accepts-malformed-slot",
            observation_id: "load.error-class",
            mutated_value: "accepted malformed save slot",
            mutation: RollbackMutation::AcceptsInput,
            detected_as: RollbackViolation::UnexpectedLoadOutcome,
        },
        ControlAttempt {
            id: "control.persistence-corrupt-rollback.commits-live-state",
            observation_id: "live-state.projection-digest",
            mutated_value: "changed to reviewed loaded-state projection digest",
            mutation: RollbackMutation::CommitsLiveState,
            detected_as: RollbackViolation::LiveStateChanged,
        },
        ControlAttempt {
            id: "control.persistence-corrupt-rollback.rewrites-slot",
            observation_id: "save-slot.digest",
            mutated_value: "changed to different valid save digest",
            mutation: RollbackMutation::RewritesSlot,
            detected_as: RollbackViolation::SlotChanged,
        },
    ]
}

fn unsupported_schema_controls() -> [ControlAttempt; 3] {
    [
        ControlAttempt {
            id: "control.persistence-unsupported-schema-rollback.accepts-maximum-schema",
            observation_id: "load.error-class",
            mutated_value: "accepted maximum-schema save slot",
            mutation: RollbackMutation::AcceptsInput,
            detected_as: RollbackViolation::UnexpectedLoadOutcome,
        },
        ControlAttempt {
            id: "control.persistence-unsupported-schema-rollback.commits-live-state",
            observation_id: "live-state.projection-digest",
            mutated_value: "changed to reviewed loaded-state projection digest",
            mutation: RollbackMutation::CommitsLiveState,
            detected_as: RollbackViolation::LiveStateChanged,
        },
        ControlAttempt {
            id: "control.persistence-unsupported-schema-rollback.rewrites-slot",
            observation_id: "save-slot.digest",
            mutated_value: "changed to schema-1 save digest",
            mutation: RollbackMutation::RewritesSlot,
            detected_as: RollbackViolation::SlotChanged,
        },
    ]
}
