use std::fs;

use super::support::{NativeScriptProbeLibrary, StandaloneProbeBuild};
use crate::{
    scenario::reviewed_native_scripts::exercise_attachment_retry, ClockControl, FixedTimestep,
    RandomnessControl, RuntimePlayAdapter,
};

#[test]
fn two_fixed_frames_retry_missing_native_storage_then_update_once() {
    let owned_build = StandaloneProbeBuild::new();
    let project_root = owned_build.owner_root().join("project");
    fs::create_dir(&project_root).expect("attachment-retry project root must be created");
    let mut adapter = RuntimePlayAdapter::install(
        ClockControl::Fixed(FixedTimestep::parse("1/60").unwrap()),
        RandomnessControl::None,
        &project_root,
        owned_build.owner_root(),
    )
    .unwrap();

    let observation =
        exercise_attachment_retry(&mut adapter, owned_build.probe().dylib_path()).unwrap();
    assert_eq!(observation.failure_count(), 1);
    assert_eq!(observation.failure_kind(), "ColumnNotRegistered");
    assert_eq!(observation.attached_count(), 1);
    assert_eq!(observation.update_count(), 1);
    assert_eq!(
        observation.pending_transition(),
        "present after first failure, consumed only after second-attempt success"
    );

    drop(adapter);
    owned_build.finish();
}

/// The probe carries the Rust script thunks that `register_script_components`
/// installs into ECS columns, and those columns keep calling them until the
/// `World` is torn down. The probe image must therefore stay mapped for the
/// process lifetime, so every load of one path has to hand back the same
/// resident handle instead of a fresh one whose drop could `dlclose` it.
#[test]
fn repeated_probe_loads_share_one_resident_handle() {
    let owned_build = StandaloneProbeBuild::new();
    let probe_path = owned_build.probe().dylib_path();

    let first = NativeScriptProbeLibrary::load(probe_path).unwrap();
    let second = NativeScriptProbeLibrary::load(probe_path).unwrap();
    assert_eq!(
        first.resident_address(),
        second.resident_address(),
        "each load of one probe path must return the single process-resident handle"
    );

    owned_build.finish();
}
