use std::{
    fs,
    path::{Component, Path, PathBuf},
};
#[cfg(test)]
use std::{fs::OpenOptions, io::Write as _};

use acacia_validation::EvidenceDigest;

use super::artifact::{
    ManagedClockArtifact, ManagedExternalFileArtifact, ManagedProducerFileArtifact,
    ManagedWorkerArtifact, ManagedWorkerCase,
};

pub(in crate::scenario) const RESULT_FILE: &str = "managed-worker-result.json";
const RESULT_LIMIT: u64 = 64 * 1024;
pub(in crate::scenario) const WORKER_ROOT_ENV: &str = "ACACIA_ACCEPTANCE_MANAGED_WORKER_ROOT";
pub(in crate::scenario) const WORKER_RESULT_ENV: &str = "ACACIA_ACCEPTANCE_MANAGED_WORKER_RESULT";
pub(in crate::scenario) const MANAGED_CLOCK_ENV: &str = "ACACIA_ACCEPTANCE_MANAGED_WORKER_CLOCK";
const FIELD_MAP_ENV: &str = "ACACIA_MANAGED_FIELD_MAP_PATH";
const FIELD_MAP_FILE: &str = "managed-artifacts/bin/ManagedRuntimeFixture/release/field_map.bin";
const EVIDENCE_ENV: &str = "ACACIA_ACCEPTANCE_MANAGED_EVIDENCE_PATH";
pub(in crate::scenario) const EVIDENCE_FILE: &str = "managed-runtime-observation.bin";

/// The paths the managed worker's CLR reads from its environment. The CLR
/// copies the process environment when it starts, so the parent sets them on
/// the worker command instead of the worker setting them on itself.
pub(in crate::scenario) fn worker_clr_environment(root: &Path) -> [(&'static str, PathBuf); 2] {
    [
        (FIELD_MAP_ENV, root.join(FIELD_MAP_FILE)),
        (EVIDENCE_ENV, root.join(EVIDENCE_FILE)),
    ]
}

pub(in crate::scenario) const PRODUCER_FILES: &[(&str, &str)] = &[
    (
        "gameplay-assembly",
        "managed-artifacts/bin/ManagedRuntimeFixture/release/ManagedRuntimeFixture.dll",
    ),
    (
        "engine-assembly",
        "managed-artifacts/bin/ManagedRuntimeFixture/release/Acacia.Engine.dll",
    ),
    (
        "gameplay-runtimeconfig",
        "managed-artifacts/bin/ManagedRuntimeFixture/release/ManagedRuntimeFixture.runtimeconfig.json",
    ),
    (
        "gameplay-deps",
        "managed-artifacts/bin/ManagedRuntimeFixture/release/ManagedRuntimeFixture.deps.json",
    ),
    ("field-map", FIELD_MAP_FILE),
    (
        "behavior-manifest",
        "managed-artifacts/bin/ManagedRuntimeFixture/release/behavior_manifest.json",
    ),
    (
        "data-manifest",
        "managed-artifacts/bin/ManagedRuntimeFixture/release/data_manifest.json",
    ),
    (
        "descriptor-manifest",
        "managed-artifacts/bin/ManagedRuntimeFixture/release/descriptor_manifest.json",
    ),
    (
        "weaver-assembly",
        "managed-artifacts/bin/Acacia.Weaver/release/Acacia.Weaver.dll",
    ),
    (
        "weaver-deps",
        "managed-artifacts/bin/Acacia.Weaver/release/Acacia.Weaver.deps.json",
    ),
    (
        "weaver-runtimeconfig",
        "managed-artifacts/bin/Acacia.Weaver/release/Acacia.Weaver.runtimeconfig.json",
    ),
    (
        "source-generator-assembly",
        "managed-artifacts/bin/Acacia.SourceGenerator/release/Acacia.SourceGenerator.dll",
    ),
    (
        "missing-export-assembly",
        "managed-artifacts/bin/ManagedMissingExport/release/ManagedMissingExport.dll",
    ),
    (
        "missing-export-runtimeconfig",
        "managed-artifacts/bin/ManagedMissingExport/release/ManagedMissingExport.runtimeconfig.json",
    ),
    (
        "missing-export-deps",
        "managed-artifacts/bin/ManagedMissingExport/release/ManagedMissingExport.deps.json",
    ),
];

pub(in crate::scenario) fn read_strict_result(
    result_path: &Path,
    working_root: &Path,
    expected_case: ManagedWorkerCase,
    expected_clock: ManagedClockArtifact,
) -> Result<ManagedWorkerArtifact, String> {
    let metadata = fs::symlink_metadata(result_path)
        .map_err(|error| format!("inspect managed worker result: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("managed worker result must be one regular file".to_owned());
    }
    if metadata.len() == 0 || metadata.len() > RESULT_LIMIT {
        return Err(format!(
            "managed worker result size {} is outside 1..={RESULT_LIMIT}",
            metadata.len()
        ));
    }
    let bytes =
        fs::read(result_path).map_err(|error| format!("read managed worker result: {error}"))?;
    let artifact = serde_json::from_slice::<ManagedWorkerArtifact>(&bytes)
        .map_err(|error| format!("parse managed worker result: {error}"))?;
    let canonical = serde_json::to_vec(&artifact)
        .map_err(|error| format!("canonicalize managed worker result: {error}"))?;
    if bytes != canonical {
        return Err("managed worker result is not exact canonical JSON".to_owned());
    }
    artifact.validate_header(expected_case, expected_clock)?;
    validate_producer(working_root, &artifact)?;
    Ok(artifact)
}

fn validate_producer(working_root: &Path, artifact: &ManagedWorkerArtifact) -> Result<(), String> {
    if artifact.producer.sdk_version.trim() != artifact.producer.sdk_version
        || artifact.producer.sdk_version.is_empty()
    {
        return Err("managed producer SDK version is not canonical".to_owned());
    }
    validate_external_file(&artifact.producer.dotnet, "dotnet muxer")?;
    let sdk_path = Path::new(&artifact.producer.sdk_path);
    if !sdk_path.is_absolute()
        || sdk_path
            .canonicalize()
            .map_err(|error| format!("canonicalize managed SDK path: {error}"))?
            != sdk_path
    {
        return Err("managed producer SDK path is not canonical absolute".to_owned());
    }
    let sdk_metadata = fs::symlink_metadata(sdk_path)
        .map_err(|error| format!("inspect managed SDK path: {error}"))?;
    if sdk_metadata.file_type().is_symlink() || !sdk_metadata.is_dir() {
        return Err("managed producer SDK path must be one real directory".to_owned());
    }
    if sdk_path.file_name().and_then(|name| name.to_str())
        != Some(artifact.producer.sdk_version.as_str())
    {
        return Err("managed producer SDK path/version do not match".to_owned());
    }
    if artifact.producer.hostfxr_version.trim() != artifact.producer.hostfxr_version
        || artifact.producer.hostfxr_version.is_empty()
        || artifact.producer.runtime_version.trim() != artifact.producer.runtime_version
        || artifact.producer.runtime_version.is_empty()
    {
        return Err("managed producer runtime versions are not canonical".to_owned());
    }
    let runtime_path = Path::new(&artifact.producer.runtime_path);
    if !runtime_path.is_absolute()
        || runtime_path
            .canonicalize()
            .map_err(|error| format!("canonicalize managed runtime path: {error}"))?
            != runtime_path
    {
        return Err("managed producer runtime path is not canonical absolute".to_owned());
    }
    let runtime_metadata = fs::symlink_metadata(runtime_path)
        .map_err(|error| format!("inspect managed runtime path: {error}"))?;
    if runtime_metadata.file_type().is_symlink() || !runtime_metadata.is_dir() {
        return Err("managed producer runtime path must be one real directory".to_owned());
    }
    if runtime_path.file_name().and_then(|name| name.to_str())
        != Some(artifact.producer.runtime_version.as_str())
    {
        return Err("managed producer runtime path/version do not match".to_owned());
    }
    let expected_anchors = [
        "dotnet.dll",
        "MSBuild.dll",
        "csc.dll",
        hostfxr_library_name(),
        coreclr_library_name(),
        "System.Private.CoreLib.dll",
    ];
    if artifact.producer.toolchain_files.len() != expected_anchors.len() {
        return Err(format!(
            "managed producer recorded {} toolchain anchors instead of {}",
            artifact.producer.toolchain_files.len(),
            expected_anchors.len()
        ));
    }
    for (anchor, expected_name) in artifact
        .producer
        .toolchain_files
        .iter()
        .zip(expected_anchors)
    {
        validate_external_file(anchor, "dotnet SDK anchor")?;
        let anchor_path = Path::new(&anchor.path);
        let expected_parent = if matches!(expected_name, "dotnet.dll" | "MSBuild.dll" | "csc.dll") {
            sdk_path
        } else if matches!(
            expected_name,
            "System.Private.CoreLib.dll" | "coreclr.dll" | "libcoreclr.dylib" | "libcoreclr.so"
        ) {
            runtime_path
        } else {
            anchor_path
                .parent()
                .and_then(Path::parent)
                .and_then(Path::parent)
                .ok_or_else(|| "managed hostfxr anchor has no host root".to_owned())?
        };
        if expected_name == hostfxr_library_name()
            && anchor_path
                .parent()
                .and_then(Path::file_name)
                .and_then(|name| name.to_str())
                != Some(artifact.producer.hostfxr_version.as_str())
        {
            return Err("managed producer hostfxr path/version do not match".to_owned());
        }
        if !anchor_path.starts_with(expected_parent)
            || anchor_path.file_name().and_then(|name| name.to_str()) != Some(expected_name)
        {
            return Err(format!(
                "managed SDK anchor `{}` is not reviewed `{expected_name}` under `{}`",
                anchor.path,
                sdk_path.display()
            ));
        }
    }
    if artifact.producer.files.len() != PRODUCER_FILES.len() {
        return Err(format!(
            "managed producer recorded {} files instead of {}",
            artifact.producer.files.len(),
            PRODUCER_FILES.len()
        ));
    }
    for (file, (expected_role, expected_path)) in artifact.producer.files.iter().zip(PRODUCER_FILES)
    {
        if file.role != *expected_role || file.path != *expected_path {
            return Err(format!(
                "managed producer file {:?} is not reviewed role/path {expected_role:?}/{expected_path:?}",
                file
            ));
        }
        validate_producer_file(working_root, file)?;
    }
    Ok(())
}

const fn hostfxr_library_name() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "hostfxr.dll"
    }
    #[cfg(target_os = "macos")]
    {
        "libhostfxr.dylib"
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        "libhostfxr.so"
    }
}

const fn coreclr_library_name() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "coreclr.dll"
    }
    #[cfg(target_os = "macos")]
    {
        "libcoreclr.dylib"
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        "libcoreclr.so"
    }
}

fn validate_producer_file(
    working_root: &Path,
    artifact: &ManagedProducerFileArtifact,
) -> Result<(), String> {
    let path = strict_relative_path(&artifact.path)?;
    let absolute = working_root.join(&path);
    let metadata = fs::symlink_metadata(&absolute)
        .map_err(|error| format!("inspect managed producer `{}`: {error}", artifact.role))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!(
            "managed producer `{}` must be one regular fixture-owned file",
            artifact.role
        ));
    }
    if metadata.len() != artifact.byte_length {
        return Err(format!(
            "managed producer `{}` length {} does not match {}",
            artifact.role,
            metadata.len(),
            artifact.byte_length
        ));
    }
    let bytes = fs::read(&absolute)
        .map_err(|error| format!("read managed producer `{}`: {error}", artifact.role))?;
    let actual = EvidenceDigest::from_bytes(&bytes);
    if actual != artifact.digest {
        return Err(format!(
            "managed producer `{}` digest {actual} does not match {}",
            artifact.role, artifact.digest
        ));
    }
    Ok(())
}

fn validate_external_file(
    artifact: &ManagedExternalFileArtifact,
    label: &str,
) -> Result<(), String> {
    let path = Path::new(&artifact.path);
    if !path.is_absolute()
        || path
            .canonicalize()
            .map_err(|error| format!("canonicalize {label}: {error}"))?
            != path
    {
        return Err(format!("{label} path is not canonical absolute"));
    }
    let metadata =
        fs::symlink_metadata(path).map_err(|error| format!("inspect {label}: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!("{label} must be one regular file"));
    }
    if metadata.len() != artifact.byte_length {
        return Err(format!(
            "{label} length {} does not match {}",
            metadata.len(),
            artifact.byte_length
        ));
    }
    let digest = EvidenceDigest::from_bytes(
        &fs::read(path).map_err(|error| format!("read {label}: {error}"))?,
    );
    if digest != artifact.digest {
        return Err(format!(
            "{label} digest {digest} does not match {}",
            artifact.digest
        ));
    }
    Ok(())
}

fn strict_relative_path(value: &str) -> Result<PathBuf, String> {
    if value.is_empty() {
        return Err("managed producer path must not be empty".to_owned());
    }
    let path = Path::new(value);
    if path.is_absolute()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(format!(
            "managed producer path `{value}` is not a strict relative path"
        ));
    }
    Ok(path.to_owned())
}

#[cfg(test)]
pub(in crate::scenario) fn worker_paths() -> (PathBuf, PathBuf, ManagedClockArtifact) {
    let root = PathBuf::from(
        std::env::var_os(WORKER_ROOT_ENV).expect("managed child requires its isolated root"),
    );
    let result = PathBuf::from(
        std::env::var_os(WORKER_RESULT_ENV).expect("managed child requires its result path"),
    );
    let root = root
        .canonicalize()
        .expect("managed child root must canonicalize");
    assert_eq!(result, root.join(RESULT_FILE));
    assert!(!result.exists());
    let clock = ManagedClockArtifact::parse_environment_value(
        &std::env::var(MANAGED_CLOCK_ENV)
            .expect("managed child requires its installed clock control"),
    )
    .expect("managed child clock control must be canonical");
    (root, result, clock)
}

#[cfg(test)]
pub(in crate::scenario) fn publish_worker_result(path: &Path, artifact: &ManagedWorkerArtifact) {
    let bytes = serde_json::to_vec(artifact).expect("serialize canonical managed worker result");
    assert!(!bytes.is_empty() && bytes.len() as u64 <= RESULT_LIMIT);
    let temporary = path.with_extension("json.partial");
    assert!(!temporary.exists());
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temporary)
        .expect("create managed worker temporary result");
    file.write_all(&bytes)
        .expect("write managed worker temporary result");
    file.sync_all()
        .expect("sync managed worker temporary result");
    drop(file);
    fs::rename(&temporary, path).expect("publish managed worker result atomically");
}
