use super::support::*;
use crate::scenario::reviewed_persistence::inspect_reviewed_save;

#[test]
fn semantic_save_artifact_matches_independent_projection_and_preserves_live_state() {
    let (mut scope, scenario_root, source_artifact) = wall_clock_persistence_scope();
    let harness = PersistenceHarness::install(&scope);
    let project_root = scope.fixture().unwrap().working_root().to_owned();
    assert_scenario_owned(&harness.root, &scenario_root, &project_root);
    let live = LivePersistenceState::reviewed();
    let before = live.clone();
    let earliest_timestamp = unix_seconds();

    let info = harness
        .manager
        .write_save(0, live.payload(), reviewed_metadata())
        .unwrap();
    let latest_timestamp = unix_seconds();
    let artifact = harness.slot_bytes();
    let artifact_digest = digest(&artifact);
    let inspected = inspect_reviewed_save(&artifact).unwrap();

    assert_eq!(
        inspected,
        expected_inspection(inspected.timestamp_unix_seconds)
    );
    assert!(inspected.timestamp_unix_seconds >= earliest_timestamp);
    assert!(inspected.timestamp_unix_seconds <= latest_timestamp);
    assert_eq!(
        info.timestamp_unix_seconds,
        inspected.timestamp_unix_seconds
    );
    assert_eq!(info.schema_version, 1);
    assert_eq!(info.metadata, reviewed_metadata());
    assert_eq!(live, before);
    assert_slot_unchanged(&harness, &artifact, &artifact_digest);
    assert_source_artifact_unchanged(&scope, &source_artifact);

    drop(harness);
    assert!(scope.teardown().unwrap().is_success());
    assert!(!scenario_root.exists());
}
