use std::{
    fs::{self, OpenOptions},
    io::Write as _,
    path::{Path, PathBuf},
};

use acacia_build::{BuildContext, BuildProfile, ImportRole, TargetPlatform};

use super::path_entry_exists;
use crate::scenario::{
    adapters::{PLATFORM_EXECUTABLE_IDENTITY_ENV, PLATFORM_TOOLCHAIN_PROBE_ENV},
    reviewed_platform_build::{
        RESULT_FILE, RESULT_LIMIT, WORKER_RESULT_ENV, WORKER_ROOT_ENV,
        artifact::{
            PlatformBuildArtifact, PlatformBuildCase, PlatformBuildObservations, RESULT_SCHEMA,
            RESULT_VERSION,
        },
        inventory::{capture_tree, relative_to_workspace},
        worker_host::observed_toolchain_executable_identity,
    },
};

pub(in crate::scenario::tests::build_package_platform) fn build_and_publish(
    case: PlatformBuildCase,
    target: TargetPlatform,
    project: fn(&Path, &PlatformBuildArtifact) -> PlatformBuildObservations,
) {
    let (root, result_path) = worker_paths();
    let toolchain_probe_id = std::env::var(PLATFORM_TOOLCHAIN_PROBE_ENV)
        .expect("platform-build child requires a probe identity");
    assert!(!toolchain_probe_id.is_empty());
    let expected_toolchain_executable_identity = std::env::var(PLATFORM_EXECUTABLE_IDENTITY_ENV)
        .expect("platform-build child requires an executable identity");
    let toolchain_executable_identity = observed_toolchain_executable_identity(case)
        .expect("capture platform-build child executable identities");
    assert_eq!(
        toolchain_executable_identity, expected_toolchain_executable_identity,
        "platform-build child executable identity differs from retained probe"
    );
    let context = BuildContext::new(&root, BuildProfile::Release, target)
        .expect("construct real platform build context");
    let build_root = context.build_dir.clone();
    let linked_root = build_root.join("linked");
    let bundle_root = build_root.join("bundle");
    let build_error =
        acacia_build::cmd_build(&root, BuildProfile::Release, target, ImportRole::Client)
            .err()
            .map(|error| format!("platform release build failed: {error}"));
    if build_error.is_some() {
        fs::create_dir_all(&linked_root)
            .expect("create linked evidence root after failed platform build");
        fs::create_dir_all(&bundle_root)
            .expect("create bundle evidence root after failed platform build");
    }
    assert_eq!(
        observed_toolchain_executable_identity(case)
            .expect("recapture platform-build child executable identities"),
        toolchain_executable_identity,
        "platform-build executable identity changed during the build"
    );

    let mut artifact = PlatformBuildArtifact {
        schema: RESULT_SCHEMA.to_owned(),
        version: RESULT_VERSION,
        case,
        toolchain_probe_id,
        toolchain_executable_identity,
        android_sdk_root: observed_android_sdk_root(case)
            .expect("capture platform-build Android SDK identity"),
        rust_target: target
            .fixed_rust_target()
            .expect("reviewed platform builds use fixed Rust targets")
            .to_owned(),
        profile: BuildProfile::Release.cargo_profile().to_owned(),
        build_error,
        build_root: relative_to_workspace(&root, &build_root).expect("record platform build root"),
        linked_root: relative_to_workspace(&root, &linked_root)
            .expect("record linked producer root"),
        bundle_root: relative_to_workspace(&root, &bundle_root).expect("record bundle root"),
        linked_files: capture_tree(&root, &linked_root).expect("capture linked producer inventory"),
        bundle_files: capture_tree(&root, &bundle_root).expect("capture bundle inventory"),
        observations: None,
    };
    artifact.observations = Some(project(&root, &artifact));
    publish_result(&result_path, &artifact);
}

fn observed_android_sdk_root(case: PlatformBuildCase) -> Result<Option<String>, String> {
    if case == PlatformBuildCase::WebRelease {
        return Ok(None);
    }
    let path = PathBuf::from(
        std::env::var_os("ANDROID_HOME")
            .ok_or_else(|| "platform-build Android child has no ANDROID_HOME".to_owned())?,
    );
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("canonicalize platform-build Android SDK: {error}"))?;
    canonical
        .to_str()
        .map(|path| Some(path.to_owned()))
        .ok_or_else(|| {
            format!(
                "platform-build Android SDK path is not UTF-8: {}",
                canonical.display()
            )
        })
}

fn worker_paths() -> (PathBuf, PathBuf) {
    let root = PathBuf::from(
        std::env::var_os(WORKER_ROOT_ENV).expect("platform-build child requires its isolated root"),
    )
    .canonicalize()
    .expect("platform-build child root must canonicalize");
    let result = PathBuf::from(
        std::env::var_os(WORKER_RESULT_ENV).expect("platform-build child requires its result path"),
    );
    assert_eq!(result, root.join(RESULT_FILE));
    assert!(
        !path_entry_exists(&result).expect("inspect platform-build result destination"),
        "platform-build result destination already has an entry"
    );
    (root, result)
}

fn publish_result(path: &Path, artifact: &PlatformBuildArtifact) {
    let bytes = serde_json::to_vec(artifact).expect("serialize canonical platform-build result");
    assert!(!bytes.is_empty() && bytes.len() as u64 <= RESULT_LIMIT);
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .expect("create new final platform-build result");
    file.write_all(&bytes).expect("write platform-build result");
    file.sync_all().expect("sync platform-build result");
}
