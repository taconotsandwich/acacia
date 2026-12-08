use std::fs;

use super::*;
use crate::scenario::reviewed_cli::artifact::{PlatformBuildObservations, RESULT_SCHEMA, RESULT_VERSION};

#[test]
fn read_result_validates_retained_android_sdk_root() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path();
    fs::create_dir(workspace.join("linked")).unwrap();
    fs::create_dir(workspace.join("bundle")).unwrap();

    let artifact = PlatformBuildArtifact {
        schema: RESULT_SCHEMA.to_owned(),
        version: RESULT_VERSION,
        case: PlatformBuildCase::AndroidRelease,
        toolchain_probe_id: "android-build-toolchain".to_owned(),
        toolchain_executable_identity: "identity-1".to_owned(),
        android_sdk_root: Some("/sdk/android".to_owned()),
        rust_target: "aarch64-linux-android".to_owned(),
        profile: "release".to_owned(),
        build_error: None,
        build_root: "build".to_owned(),
        linked_root: "linked".to_owned(),
        bundle_root: "bundle".to_owned(),
        linked_files: Vec::new(),
        bundle_files: Vec::new(),
        observations: Some(PlatformBuildObservations::Android {
            gradle_project: "ok".to_owned(),
            runtime_library_machine: "aarch64".to_owned(),
            runtime_library_provenance: "ok".to_owned(),
            staging_provenance: "ok".to_owned(),
        }),
    };
    let result_path = workspace.join("result.json");
    fs::write(&result_path, serde_json::to_vec(&artifact).unwrap()).unwrap();

    let parsed = read_result(
        &result_path,
        workspace,
        PlatformBuildCase::AndroidRelease,
        "android-build-toolchain",
        "identity-1",
        Some(Path::new("/sdk/android")),
    )
    .unwrap();
    assert_eq!(parsed, artifact);

    let error = read_result(
        &result_path,
        workspace,
        PlatformBuildCase::AndroidRelease,
        "android-build-toolchain",
        "identity-1",
        Some(Path::new("/sdk/other")),
    )
    .unwrap_err();
    assert!(error.contains("Android SDK"), "{error}");
}
