use acacia_storage::PersistenceError;
use acacia_validation::EvidenceDigest;

use super::{
    oracle::{inspect_reviewed_save, ReviewedSaveError},
    support::{apply_slot, digest, FixtureLoadError, LivePersistenceState, PersistenceHarness},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ReviewedRollbackInput {
    Malformed,
    UnsupportedSchema { expected: u32, actual: u32 },
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RollbackLoadOutcome {
    InvalidData,
    UnsupportedSchema { expected: u32, actual: u32 },
    Accepted,
    OtherError,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct RecordedLiveProjection {
    state: LivePersistenceState,
    digest: EvidenceDigest,
}

impl RecordedLiveProjection {
    pub(super) fn capture(state: &LivePersistenceState) -> Self {
        Self {
            state: state.clone(),
            digest: live_projection_digest(state),
        }
    }

    pub(super) const fn state(&self) -> &LivePersistenceState {
        &self.state
    }

    pub(super) const fn digest(&self) -> &EvidenceDigest {
        &self.digest
    }

    fn is_self_consistent(&self) -> bool {
        self.digest == live_projection_digest(&self.state)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct RecordedSlotProjection {
    byte_length: usize,
    digest: EvidenceDigest,
}

impl RecordedSlotProjection {
    pub(super) fn capture(bytes: &[u8]) -> Self {
        Self {
            byte_length: bytes.len(),
            digest: digest(bytes),
        }
    }

    pub(super) const fn digest(&self) -> &EvidenceDigest {
        &self.digest
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct RollbackObservation {
    pub(super) input: ReviewedRollbackInput,
    pub(super) load_outcome: RollbackLoadOutcome,
    pub(super) live_before: RecordedLiveProjection,
    pub(super) live_after: RecordedLiveProjection,
    pub(super) slot_before: RecordedSlotProjection,
    pub(super) slot_after: RecordedSlotProjection,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RollbackExpectation {
    Malformed,
    UnsupportedSchema { expected: u32, actual: u32 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RollbackViolation {
    WrongInputClass,
    UnexpectedLoadOutcome,
    InvalidLiveProjection,
    LiveStateChanged,
    SlotChanged,
}

pub(super) fn observe_rollback(
    harness: &PersistenceHarness,
    input: &[u8],
    live: &mut LivePersistenceState,
) -> RollbackObservation {
    let input = match inspect_reviewed_save(input) {
        Err(ReviewedSaveError::Malformed(_)) => ReviewedRollbackInput::Malformed,
        Err(ReviewedSaveError::UnsupportedSchema { expected, actual }) => {
            ReviewedRollbackInput::UnsupportedSchema { expected, actual }
        }
        Err(ReviewedSaveError::UnsupportedFormat { .. }) | Ok(_) => ReviewedRollbackInput::Other,
    };
    let slot_before = RecordedSlotProjection::capture(&harness.slot_bytes());
    let live_before = RecordedLiveProjection::capture(live);
    let load_outcome = match apply_slot(&harness.manager, live) {
        Ok(()) => RollbackLoadOutcome::Accepted,
        Err(FixtureLoadError::Persistence(PersistenceError::InvalidData(_))) => {
            RollbackLoadOutcome::InvalidData
        }
        Err(FixtureLoadError::Persistence(_) | FixtureLoadError::Projection(_)) => {
            RollbackLoadOutcome::OtherError
        }
    };
    let live_after = RecordedLiveProjection::capture(live);
    let slot_after = RecordedSlotProjection::capture(&harness.slot_bytes());
    RollbackObservation {
        input,
        load_outcome,
        live_before,
        live_after,
        slot_before,
        slot_after,
    }
}

pub(super) fn qualify_rollback(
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

fn live_projection_digest(state: &LivePersistenceState) -> EvidenceDigest {
    let mut bytes = b"acacia-persistence-live-projection\0v1".to_vec();
    push_string(&mut bytes, &state.level);
    bytes.extend_from_slice(&state.score.to_le_bytes());
    bytes.extend_from_slice(&state.health.to_le_bytes());
    bytes.extend_from_slice(
        &u64::try_from(state.inventory.len())
            .expect("persistence inventory length fits u64")
            .to_le_bytes(),
    );
    for item in &state.inventory {
        push_string(&mut bytes, item);
    }
    EvidenceDigest::from_bytes(&bytes)
}

fn push_string(bytes: &mut Vec<u8>, value: &str) {
    bytes.extend_from_slice(
        &u64::try_from(value.len())
            .expect("persistence string length fits u64")
            .to_le_bytes(),
    );
    bytes.extend_from_slice(value.as_bytes());
}
