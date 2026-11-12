use acacia_binary::Value;
use acacia_binary::binary_value::encode_table;

use super::support::*;
use crate::scenario::reviewed_persistence::inspect_reviewed_save;

#[test]
fn semantic_load_applies_independently_authored_save_projection() {
    let (mut scope, scenario_root, source_artifact) = persistence_scope();
    let harness = PersistenceHarness::install(&scope);
    let reviewed_bytes = approved_save_bytes();
    let reviewed_digest = digest(&reviewed_bytes);
    harness.place_slot(&reviewed_bytes);
    let inspected = inspect_reviewed_save(&reviewed_bytes).unwrap();
    assert_eq!(inspected, expected_inspection(1_700_000_000));
    let mut live = LivePersistenceState::sentinel();
    let sentinel = live.clone();
    assert_ne!(sentinel, LivePersistenceState::reviewed());

    apply_slot(&harness.manager, &mut live).unwrap();

    assert_eq!(live, LivePersistenceState::reviewed());
    assert_ne!(live, sentinel);
    assert_slot_unchanged(&harness, &reviewed_bytes, &reviewed_digest);
    assert_source_artifact_unchanged(&scope, &source_artifact);

    drop(harness);
    assert!(scope.teardown().unwrap().is_success());
    assert!(!scenario_root.exists());
}

#[test]
fn semantic_load_validates_the_complete_candidate_before_committing() {
    let (mut scope, scenario_root, source_artifact) = persistence_scope();
    let harness = PersistenceHarness::install(&scope);
    let mut invalid_fields = LivePersistenceState::reviewed().fields();
    invalid_fields.insert(
        "health".to_owned(),
        Value::String("not-an-integer".to_owned()),
    );
    harness
        .manager
        .write_save(
            0,
            encode_table(&invalid_fields).unwrap(),
            reviewed_metadata(),
        )
        .unwrap();
    let mut live = LivePersistenceState::sentinel();
    let before = live.clone();

    let error = apply_slot(&harness.manager, &mut live).unwrap_err();

    match error {
        FixtureLoadError::Projection(error) => {
            assert_eq!(error, ProjectionError::WrongType("health"));
        }
        FixtureLoadError::Persistence(error) => {
            panic!("candidate validation unexpectedly reached a persistence error: {error}")
        }
    }
    assert_eq!(live, before);
    assert_source_artifact_unchanged(&scope, &source_artifact);

    drop(harness);
    assert!(scope.teardown().unwrap().is_success());
    assert!(!scenario_root.exists());
}
