use acacia_storage::PersistenceError;

use super::{
    oracle::{inspect_reviewed_save, inspect_save, ReviewedSaveError, REVIEWED_SCHEMA},
    support::*,
};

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

    let error = apply_slot(&harness.manager, &mut live).unwrap_err();

    assert!(matches!(
        error,
        FixtureLoadError::Persistence(PersistenceError::InvalidData(_))
    ));
    assert_eq!(live, before);
    assert_slot_unchanged(&harness, &corrupt, &corrupt_digest);

    let valid = approved_save_bytes();
    harness.place_slot(&valid);
    apply_slot(&harness.manager, &mut live).unwrap();
    assert_eq!(live, LivePersistenceState::reviewed());
    assert_ne!(live, before);
    assert_source_artifact_unchanged(&scope, &source_artifact);

    assert!(scope.teardown().unwrap().is_success());
    assert!(!scenario_root.exists());
}

#[test]
fn unsupported_schema_returns_invalid_data_without_committing_or_rewriting() {
    let (mut scope, scenario_root, source_artifact) = persistence_scope();
    let harness = PersistenceHarness::install(&scope);
    let unsupported_schema = REVIEWED_SCHEMA + 1;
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

    let error = apply_slot(&harness.manager, &mut live).unwrap_err();

    assert!(matches!(
        error,
        FixtureLoadError::Persistence(PersistenceError::InvalidData(_))
    ));
    assert_eq!(live, before);
    assert_slot_unchanged(&harness, &unsupported, &unsupported_digest);

    let valid = with_schema(unsupported.clone(), REVIEWED_SCHEMA);
    assert!(inspect_reviewed_save(&valid).is_ok());
    harness.place_slot(&valid);
    apply_slot(&harness.manager, &mut live).unwrap();
    assert_eq!(live, LivePersistenceState::reviewed());
    assert_ne!(live, before);
    assert_source_artifact_unchanged(&scope, &source_artifact);

    assert!(scope.teardown().unwrap().is_success());
    assert!(!scenario_root.exists());
}
