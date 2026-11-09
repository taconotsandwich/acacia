use acacia_validation::{
    EvidenceDefinitionId, GherkinScenarioId, MutationId, NegativeControlId, OracleId,
};

use super::support::*;
use crate::scenario::reviewed_persistence::{
    REVIEWED_SCHEMA, RecordedLiveProjection, RecordedSlotProjection, ReviewedSaveError,
    RollbackExpectation, RollbackLoadOutcome, RollbackObservation, RollbackViolation,
    inspect_reviewed_save, inspect_save, observe_rollback, qualify_rollback,
};

const CORRUPT_SCENARIO_ID: &str = "runtime-persistence-corrupt-rollback-001";
const CORRUPT_EVIDENCE_ID: &str = "acceptance.runtime-persistence-corrupt-rollback-001";
const UNSUPPORTED_SCENARIO_ID: &str = "runtime-persistence-unsupported-schema-rollback-001";
const UNSUPPORTED_EVIDENCE_ID: &str =
    "acceptance.runtime-persistence-unsupported-schema-rollback-001";
const UNSUPPORTED_SCHEMA: u32 = u32::MAX;

#[derive(Clone, Copy)]
struct RollbackControl {
    control_id: &'static str,
    mutation_id: &'static str,
    mutation: RollbackMutation,
    detected_as: RollbackViolation,
}

#[derive(Clone, Copy)]
enum RollbackMutation {
    AcceptsInput,
    CommitsLiveState,
    RewritesSlot,
}

#[test]
fn corrupt_save_returns_invalid_data_without_committing_or_rewriting() {
    let (mut scope, scenario_root, source_artifact) = persistence_scope();
    let harness = PersistenceHarness::install(&scope);
    let corrupt = corrupt_save_bytes();
    assert!(matches!(
        inspect_reviewed_save(&corrupt),
        Err(ReviewedSaveError::Malformed(_))
    ));
    harness.place_slot(&corrupt);
    let corrupt_digest = digest(&corrupt);
    let mut live = LivePersistenceState::sentinel();
    let before = live.clone();

    let observation =
        observe_rollback(&harness.manager, &harness.slot, &corrupt, &mut live).unwrap();

    qualify_rollback(RollbackExpectation::Malformed, &observation).unwrap();
    assert_eq!(live, before);
    assert_eq!(observation.live_before.state(), &before);
    assert_eq!(observation.live_after.state(), &before);
    assert_eq!(observation.slot_before.digest(), &corrupt_digest);
    assert_eq!(observation.slot_after.digest(), &corrupt_digest);
    assert_eq!(
        observation.live_before.digest(),
        observation.live_after.digest()
    );
    assert_slot_unchanged(&harness, &corrupt, &corrupt_digest);
    assert_control_detection(
        CORRUPT_SCENARIO_ID,
        CORRUPT_EVIDENCE_ID,
        RollbackExpectation::Malformed,
        &observation,
        &corrupt_controls(),
    );

    let valid = approved_save_bytes();
    harness.place_slot(&valid);
    apply_slot(&harness.manager, &mut live).unwrap();
    assert_eq!(live, LivePersistenceState::reviewed());
    assert_ne!(live, before);
    assert_source_artifact_unchanged(&scope, &source_artifact);

    drop(harness);
    assert!(scope.teardown().unwrap().is_success());
    assert!(!scenario_root.exists());
}

#[test]
fn unsupported_schema_requires_a_typed_versioned_error_without_committing_or_rewriting() {
    let (mut scope, scenario_root, source_artifact) = persistence_scope();
    let harness = PersistenceHarness::install(&scope);
    assert_eq!(
        REVIEWED_SCHEMA, 1,
        "the reviewed maximum-schema control is exact"
    );
    let unsupported_schema = UNSUPPORTED_SCHEMA;
    let unsupported = with_schema(approved_save_bytes(), unsupported_schema);
    let structurally_valid = inspect_save(&unsupported).unwrap();
    assert_eq!(structurally_valid.schema, unsupported_schema);
    assert_eq!(
        inspect_reviewed_save(&unsupported),
        Err(ReviewedSaveError::UnsupportedSchema {
            expected: REVIEWED_SCHEMA,
            actual: unsupported_schema,
        })
    );
    harness.place_slot(&unsupported);
    let unsupported_digest = digest(&unsupported);
    let mut live = LivePersistenceState::sentinel();
    let before = live.clone();

    let observation =
        observe_rollback(&harness.manager, &harness.slot, &unsupported, &mut live).unwrap();
    let expectation = RollbackExpectation::UnsupportedSchema {
        expected: REVIEWED_SCHEMA,
        actual: unsupported_schema,
    };

    assert_eq!(
        observation.load_outcome,
        RollbackLoadOutcome::UnsupportedSchema {
            expected: REVIEWED_SCHEMA,
            actual: unsupported_schema,
        },
        "the public load boundary must preserve the typed unsupported-schema identity"
    );
    qualify_rollback(expectation, &observation).unwrap();
    assert_eq!(live, before);
    assert_eq!(observation.live_before.state(), &before);
    assert_eq!(observation.live_after.state(), &before);
    assert_eq!(observation.slot_before.digest(), &unsupported_digest);
    assert_eq!(observation.slot_after.digest(), &unsupported_digest);
    assert_eq!(
        observation.live_before.digest(),
        observation.live_after.digest()
    );
    assert_slot_unchanged(&harness, &unsupported, &unsupported_digest);
    assert_control_detection(
        UNSUPPORTED_SCENARIO_ID,
        UNSUPPORTED_EVIDENCE_ID,
        expectation,
        &observation,
        &unsupported_controls(),
    );

    let valid = with_schema(unsupported.clone(), REVIEWED_SCHEMA);
    assert!(inspect_reviewed_save(&valid).is_ok());
    harness.place_slot(&valid);
    apply_slot(&harness.manager, &mut live).unwrap();
    assert_eq!(live, LivePersistenceState::reviewed());
    assert_ne!(live, before);
    assert_source_artifact_unchanged(&scope, &source_artifact);

    drop(harness);
    assert!(scope.teardown().unwrap().is_success());
    assert!(!scenario_root.exists());
}

fn corrupt_controls() -> [RollbackControl; 3] {
    [
        RollbackControl {
            control_id: "control.persistence-corrupt-rollback.accepts-malformed-slot",
            mutation_id: "mutation.persistence-corrupt-rollback.accepts-malformed-slot",
            mutation: RollbackMutation::AcceptsInput,
            detected_as: RollbackViolation::UnexpectedLoadOutcome,
        },
        RollbackControl {
            control_id: "control.persistence-corrupt-rollback.commits-live-state",
            mutation_id: "mutation.persistence-corrupt-rollback.commits-live-state",
            mutation: RollbackMutation::CommitsLiveState,
            detected_as: RollbackViolation::LiveStateChanged,
        },
        RollbackControl {
            control_id: "control.persistence-corrupt-rollback.rewrites-slot",
            mutation_id: "mutation.persistence-corrupt-rollback.rewrites-slot",
            mutation: RollbackMutation::RewritesSlot,
            detected_as: RollbackViolation::SlotChanged,
        },
    ]
}

fn unsupported_controls() -> [RollbackControl; 3] {
    [
        RollbackControl {
            control_id: "control.persistence-unsupported-schema-rollback.accepts-maximum-schema",
            mutation_id: "mutation.persistence-unsupported-schema-rollback.accepts-maximum-schema",
            mutation: RollbackMutation::AcceptsInput,
            detected_as: RollbackViolation::UnexpectedLoadOutcome,
        },
        RollbackControl {
            control_id: "control.persistence-unsupported-schema-rollback.commits-live-state",
            mutation_id: "mutation.persistence-unsupported-schema-rollback.commits-live-state",
            mutation: RollbackMutation::CommitsLiveState,
            detected_as: RollbackViolation::LiveStateChanged,
        },
        RollbackControl {
            control_id: "control.persistence-unsupported-schema-rollback.rewrites-slot",
            mutation_id: "mutation.persistence-unsupported-schema-rollback.rewrites-slot",
            mutation: RollbackMutation::RewritesSlot,
            detected_as: RollbackViolation::SlotChanged,
        },
    ]
}

fn assert_control_detection(
    scenario_id: &str,
    evidence_id: &str,
    expectation: RollbackExpectation,
    baseline: &RollbackObservation,
    controls: &[RollbackControl],
) {
    GherkinScenarioId::parse(scenario_id).expect("reviewed rollback scenario ID is canonical");
    OracleId::parse(scenario_id).expect("reviewed rollback oracle ID is canonical");
    EvidenceDefinitionId::parse(evidence_id).expect("reviewed rollback evidence ID is canonical");
    for control in controls {
        NegativeControlId::parse(control.control_id)
            .expect("reviewed rollback control ID is canonical");
        MutationId::parse(control.mutation_id).expect("reviewed rollback mutation ID is canonical");
        let mut mutated = baseline.clone();
        match control.mutation {
            RollbackMutation::AcceptsInput => {
                mutated.load_outcome = RollbackLoadOutcome::Accepted;
            }
            RollbackMutation::CommitsLiveState => {
                mutated.live_after =
                    RecordedLiveProjection::capture(&LivePersistenceState::reviewed());
            }
            RollbackMutation::RewritesSlot => {
                mutated.slot_after = RecordedSlotProjection::capture(&approved_save_bytes());
            }
        }
        assert_eq!(
            qualify_rollback(expectation, &mutated),
            Err(control.detected_as),
            "same rollback oracle missed control `{}` / mutation `{}`",
            control.control_id,
            control.mutation_id
        );
    }
}
