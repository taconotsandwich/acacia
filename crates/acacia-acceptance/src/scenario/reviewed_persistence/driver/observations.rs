use super::{PersistenceResult, PersistenceScenario, ReviewedPersistenceAssertion, SaveOutcome};
use crate::{
    AcceptanceWorld,
    scenario::reviewed_persistence::{
        LivePersistenceState, REVIEWED_FORMAT, REVIEWED_SCHEMA, RecordedLiveProjection, RecordedSlotProjection,
        RollbackExpectation, RollbackLoadOutcome, RollbackViolation, expected_inspection, qualify_rollback,
        reviewed_metadata,
    },
};

impl AcceptanceWorld {
    pub fn record_reviewed_persistence_then(&mut self, assertion: ReviewedPersistenceAssertion) -> Result<(), String> {
        let key = format!("{assertion:?}");
        if !self.reviewed_persistence.recorded.insert(key) {
            return Err(format!(
                "reviewed persistence assertion `{assertion:?}` was recorded more than once"
            ));
        }
        let result = self
            .reviewed_persistence
            .result
            .as_ref()
            .ok_or_else(|| "reviewed persistence Then ran before When".to_owned())?;
        match (assertion, result) {
            (ReviewedPersistenceAssertion::SavedArtifact, PersistenceResult::Save { outcome, .. }) => {
                verify_save_outcome(outcome)
            }
            (
                ReviewedPersistenceAssertion::SavePreservedLiveState,
                PersistenceResult::Save {
                    live_before,
                    live_after,
                    ..
                },
            ) => {
                if live_before != live_after {
                    return Err(format!("live state changed from {live_before:?} to {live_after:?}"));
                }
                Ok(())
            }
            (ReviewedPersistenceAssertion::LoadedProjection, PersistenceResult::Load { outcome, live }) => {
                if outcome.is_err() || live != &LivePersistenceState::reviewed() {
                    return Err(format!("load outcome={outcome:?}; live={live:?}"));
                }
                Ok(())
            }
            (ReviewedPersistenceAssertion::InvalidDataError, PersistenceResult::Rollback(observation)) => {
                if observation.load_outcome != RollbackLoadOutcome::InvalidData {
                    return Err(format!("observed {:?}", observation.load_outcome));
                }
                Ok(())
            }
            (ReviewedPersistenceAssertion::UnsupportedSchemaError, PersistenceResult::Rollback(observation)) => {
                if observation.load_outcome
                    != (RollbackLoadOutcome::UnsupportedSchema {
                        expected: REVIEWED_SCHEMA,
                        actual: REVIEWED_SCHEMA + 1,
                    })
                {
                    return Err(format!("observed {:?}", observation.load_outcome));
                }
                Ok(())
            }
            (ReviewedPersistenceAssertion::FailedLoadPreservedLiveState, PersistenceResult::Rollback(observation)) => {
                if observation.live_before != observation.live_after {
                    return Err(format!(
                        "live projection changed from {:?} to {:?}",
                        observation.live_before.digest(),
                        observation.live_after.digest()
                    ));
                }
                Ok(())
            }
            (ReviewedPersistenceAssertion::FailedLoadPreservedSlot, PersistenceResult::Rollback(observation)) => {
                let scenario = self
                    .reviewed_persistence
                    .scenario
                    .ok_or_else(|| "reviewed persistence scenario was not installed".to_owned())?;
                if !matches!(
                    scenario,
                    PersistenceScenario::CorruptRollback | PersistenceScenario::UnsupportedSchemaRollback
                ) {
                    return Err(format!("slot rollback assertion does not belong to {scenario:?}"));
                }
                if observation.slot_before != observation.slot_after {
                    return Err(format!(
                        "slot digest changed from {:?} to {:?}",
                        observation.slot_before.digest(),
                        observation.slot_after.digest()
                    ));
                }
                Ok(())
            }
            (assertion, result) => Err(format!(
                "reviewed persistence assertion {assertion:?} does not belong to result {result:?}"
            )),
        }
    }

    pub(super) fn record_reviewed_persistence_controls(&mut self, scenario: PersistenceScenario) -> Result<(), String> {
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
                return Err("reviewed persistence controls ran before the rollback result was stored".to_owned());
            }
        };
        let approved_save = self.read_reviewed_save_fixture()?;
        let (controls, expectation, expected_outcome) = match scenario {
            PersistenceScenario::CorruptRollback => (
                corrupt_controls(),
                RollbackExpectation::Malformed,
                RollbackLoadOutcome::InvalidData,
            ),
            PersistenceScenario::UnsupportedSchemaRollback => (
                unsupported_schema_controls(),
                RollbackExpectation::UnsupportedSchema {
                    expected: REVIEWED_SCHEMA,
                    actual: REVIEWED_SCHEMA + 1,
                },
                RollbackLoadOutcome::UnsupportedSchema {
                    expected: REVIEWED_SCHEMA,
                    actual: REVIEWED_SCHEMA + 1,
                },
            ),
            _ => return Ok(()),
        };
        let mut qualifier_baseline = actual;
        qualifier_baseline.load_outcome = expected_outcome;
        qualify_rollback(expectation, &qualifier_baseline).map_err(|violation| {
            format!("reviewed rollback control baseline does not satisfy its own oracle: {violation:?}")
        })?;
        for control in controls {
            let mut mutated = qualifier_baseline.clone();
            match control.mutation {
                RollbackMutation::AcceptsInput => {
                    mutated.load_outcome = RollbackLoadOutcome::Accepted;
                }
                RollbackMutation::CommitsLiveState => {
                    mutated.live_after = RecordedLiveProjection::capture(&LivePersistenceState::reviewed());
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
        }
        self.reviewed_persistence.controls_recorded = true;
        Ok(())
    }
}

fn verify_save_outcome(outcome: &SaveOutcome) -> Result<(), String> {
    let observation = match outcome {
        SaveOutcome::Written(observation) => observation,
        SaveOutcome::Rejected(error) => return Err(format!("save rejected: {error}")),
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
    if !container_matches {
        return Err(format!("observed save container {observation:?}"));
    }
    let fields_match = observation
        .inspection
        .as_ref()
        .is_ok_and(|inspected| inspected.fields == expected.fields);
    if !fields_match {
        return Err(format!("observed save fields {:?}", observation.inspection));
    }
    let metadata_match = observation.inspection.as_ref().is_ok_and(|inspected| {
        inspected.metadata == reviewed_metadata() && observation.info_metadata == reviewed_metadata()
    });
    if !metadata_match {
        return Err(format!(
            "observed save metadata inspection={:?}; info={:?}",
            observation.inspection, observation.info_metadata
        ));
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct ControlAttempt {
    id: &'static str,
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
            mutation: RollbackMutation::AcceptsInput,
            detected_as: RollbackViolation::UnexpectedLoadOutcome,
        },
        ControlAttempt {
            id: "control.persistence-corrupt-rollback.commits-live-state",
            mutation: RollbackMutation::CommitsLiveState,
            detected_as: RollbackViolation::LiveStateChanged,
        },
        ControlAttempt {
            id: "control.persistence-corrupt-rollback.rewrites-slot",
            mutation: RollbackMutation::RewritesSlot,
            detected_as: RollbackViolation::SlotChanged,
        },
    ]
}

fn unsupported_schema_controls() -> [ControlAttempt; 3] {
    [
        ControlAttempt {
            id: "control.persistence-unsupported-schema-rollback.accepts-newer-schema",
            mutation: RollbackMutation::AcceptsInput,
            detected_as: RollbackViolation::UnexpectedLoadOutcome,
        },
        ControlAttempt {
            id: "control.persistence-unsupported-schema-rollback.commits-live-state",
            mutation: RollbackMutation::CommitsLiveState,
            detected_as: RollbackViolation::LiveStateChanged,
        },
        ControlAttempt {
            id: "control.persistence-unsupported-schema-rollback.rewrites-slot",
            mutation: RollbackMutation::RewritesSlot,
            detected_as: RollbackViolation::SlotChanged,
        },
    ]
}
