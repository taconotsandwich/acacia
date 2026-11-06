use std::fs;

use super::super::super::unique_feature_directory;
use crate::{
    ClockControl, FixedTimestep, RandomnessControl, RuntimePlayAdapter,
    scenario::reviewed_native_scripts::exercise_attachment_retry,
};

#[test]
fn two_fixed_frames_retry_missing_native_storage_then_update_once() {
    let owner_root = unique_feature_directory();
    let project_root = owner_root.join("project");
    fs::create_dir_all(&project_root).expect("attachment-retry project root must be created");
    let mut adapter = RuntimePlayAdapter::install(
        ClockControl::Fixed(FixedTimestep::parse("1/60").unwrap()),
        RandomnessControl::None,
        &project_root,
        &owner_root,
    )
    .unwrap();

    let observation = exercise_attachment_retry(&mut adapter).unwrap();
    assert_eq!(observation.failure_count(), 1);
    assert_eq!(observation.failure_kind(), "ColumnNotRegistered");
    assert_eq!(observation.attached_count(), 1);
    assert_eq!(observation.update_count(), 1);
    assert_eq!(
        observation.pending_transition(),
        "present after first failure, consumed only after second-attempt success"
    );

    drop(adapter);
    fs::remove_dir_all(&owner_root).expect("attachment-retry root must be removable");
}
