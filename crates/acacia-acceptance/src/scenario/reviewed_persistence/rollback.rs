use std::{fs, path::Path};

use acacia_storage::{PersistenceError, PersistenceManager};
use acacia_validation::EvidenceDigest;

use super::{
    inspector::{ReviewedSaveError, inspect_reviewed_save},
    state::{FixtureLoadError, LivePersistenceState, apply_slot, live_projection_digest},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::scenario) enum ReviewedRollbackInput {
    Malformed,
    UnsupportedSchema { expected: u32, actual: u32 },
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::scenario) enum RollbackLoadOutcome {
    InvalidData,
    UnsupportedSchema { expected: u32, actual: u32 },
    Accepted,
    OtherError,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::scenario) struct RecordedLiveProjection {
    state: LivePersistenceState,
    digest: EvidenceDigest,
}

impl RecordedLiveProjection {
    pub(in crate::scenario) fn capture(state: &LivePersistenceState) -> Self {
        Self {
            state: state.clone(),
            digest: live_projection_digest(state),
        }
    }

    #[cfg(test)]
    pub(in crate::scenario) const fn state(&self) -> &LivePersistenceState {
        &self.state
    }

    pub(in crate::scenario) const fn digest(&self) -> &EvidenceDigest {
        &self.digest
    }

    fn is_self_consistent(&self) -> bool {
        self.digest == live_projection_digest(&self.state)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::scenario) struct RecordedSlotProjection {
    byte_length: usize,
    digest: EvidenceDigest,
}

impl RecordedSlotProjection {
    pub(in crate::scenario) fn capture(bytes: &[u8]) -> Self {
        Self {
            byte_length: bytes.len(),
            digest: EvidenceDigest::from_bytes(bytes),
        }
    }

    pub(in crate::scenario) const fn digest(&self) -> &EvidenceDigest {
        &self.digest
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::scenario) struct RollbackObservation {
    pub(in crate::scenario) input: ReviewedRollbackInput,
    pub(in crate::scenario) load_outcome: RollbackLoadOutcome,
    pub(in crate::scenario) live_before: RecordedLiveProjection,
    pub(in crate::scenario) live_after: RecordedLiveProjection,
    pub(in crate::scenario) slot_before: RecordedSlotProjection,
    pub(in crate::scenario) slot_after: RecordedSlotProjection,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::scenario) enum RollbackExpectation {
    Malformed,
    UnsupportedSchema { expected: u32, actual: u32 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::scenario) enum RollbackViolation {
    WrongInputClass,
    UnexpectedLoadOutcome,
    InvalidLiveProjection,
    LiveStateChanged,
    SlotChanged,
}

pub(in crate::scenario) fn observe_rollback(
    manager: &PersistenceManager,
    slot: &Path,
    input: &[u8],
    live: &mut LivePersistenceState,
) -> Result<RollbackObservation, String> {
    let input = match inspect_reviewed_save(input) {
        Err(ReviewedSaveError::Malformed(_)) => ReviewedRollbackInput::Malformed,
        Err(ReviewedSaveError::UnsupportedSchema { expected, actual }) => {
            ReviewedRollbackInput::UnsupportedSchema { expected, actual }
        }
        Err(ReviewedSaveError::UnsupportedFormat { .. }) | Ok(_) => ReviewedRollbackInput::Other,
    };
    let slot_before = RecordedSlotProjection::capture(
        &fs::read(slot).map_err(|error| format!("read persistence slot before load: {error}"))?,
    );
    let live_before = RecordedLiveProjection::capture(live);
    let load_outcome = match apply_slot(manager, live) {
        Ok(()) => RollbackLoadOutcome::Accepted,
        Err(FixtureLoadError::Persistence(PersistenceError::UnsupportedSchema {
            expected,
            actual,
        })) => RollbackLoadOutcome::UnsupportedSchema { expected, actual },
        Err(FixtureLoadError::Persistence(PersistenceError::InvalidData(_))) => {
            RollbackLoadOutcome::InvalidData
        }
        Err(FixtureLoadError::Persistence(_) | FixtureLoadError::Projection(_)) => {
            RollbackLoadOutcome::OtherError
        }
    };
    let live_after = RecordedLiveProjection::capture(live);
    let slot_after = RecordedSlotProjection::capture(
        &fs::read(slot).map_err(|error| format!("read persistence slot after load: {error}"))?,
    );
    Ok(RollbackObservation {
        input,
        load_outcome,
        live_before,
        live_after,
        slot_before,
        slot_after,
    })
}

pub(in crate::scenario) fn qualify_rollback(
    expectation: RollbackExpectation,
    observation: &RollbackObservation,
) -> Result<(), RollbackViolation> {
    let input_matches = match (expectation, observation.input) {
        (RollbackExpectation::Malformed, ReviewedRollbackInput::Malformed) => true,
        (
            RollbackExpectation::UnsupportedSchema {
                expected: expected_schema,
                actual: actual_schema,
            },
            ReviewedRollbackInput::UnsupportedSchema { expected, actual },
        ) => expected == expected_schema && actual == actual_schema,
        _ => false,
    };
    if !input_matches {
        return Err(RollbackViolation::WrongInputClass);
    }
    let expected_outcome = match expectation {
        RollbackExpectation::Malformed => RollbackLoadOutcome::InvalidData,
        RollbackExpectation::UnsupportedSchema { expected, actual } => {
            RollbackLoadOutcome::UnsupportedSchema { expected, actual }
        }
    };
    if observation.load_outcome != expected_outcome {
        return Err(RollbackViolation::UnexpectedLoadOutcome);
    }
    if !observation.live_before.is_self_consistent() || !observation.live_after.is_self_consistent()
    {
        return Err(RollbackViolation::InvalidLiveProjection);
    }
    if observation.live_before != observation.live_after {
        return Err(RollbackViolation::LiveStateChanged);
    }
    if observation.slot_before != observation.slot_after {
        return Err(RollbackViolation::SlotChanged);
    }
    Ok(())
}
