use std::{
    fs::{self, File, OpenOptions},
    io::Write as _,
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

use acacia_validation::EvidenceDigest;

use super::{
    artifact::{
        ManagedExternalFileArtifact, ManagedProducerFileArtifact, ManagedWorkerArtifact,
        ManagedWorkerCase,
    },
    fixture::PRODUCER_FILES,
};
use crate::{
    identify_fixture_source, FixtureIdentity, FixtureSourceKind, FixtureWorkspace,
    ScenarioProcessRegistry,
};

const FIXTURE_NAME: &str = "managed_runtime";
const RESULT_FILE: &str = "managed-worker-result.json";
const RESULT_LIMIT: u64 = 64 * 1024;
const WORKER_ROOT_ENV: &str = "ACACIA_ACCEPTANCE_MANAGED_WORKER_ROOT";
const WORKER_RESULT_ENV: &str = "ACACIA_ACCEPTANCE_MANAGED_WORKER_RESULT";
const WORKER_TIMEOUT: Duration = Duration::from_secs(600);

pub(super) struct ManagedWorkerScenario {
    identity: FixtureIdentity,
    workspace: Option<FixtureWorkspace>,
    processes: ScenarioProcessRegistry,
    finished: bool,
}

impl ManagedWorkerScenario {
    pub(super) fn new() -> Self {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let identity = identify_fixture_source(
            FIXTURE_NAME,
            FixtureSourceKind::Local,
            &manifest_dir.join("tests/fixtures"),
            &manifest_dir.join("../../samples"),
        )
        .expect("capture immutable managed-runtime fixture identity");
        let workspace =
            FixtureWorkspace::copy_from_identity(&identity).expect("copy managed-runtime fixture");
        Self {
            identity,
            workspace: Some(workspace),
            processes: ScenarioProcessRegistry::default(),
            finished: false,
        }
    }

    pub(super) fn run(&mut self, case: ManagedWorkerCase) -> Result<ManagedWorkerArtifact, String> {
        let workspace = self
            .workspace
            .as_ref()
            .ok_or_else(|| "managed worker workspace was already removed".to_owned())?;
        let result_path = workspace.working_root().join(RESULT_FILE);
        if result_path.exists() {
            return Err(format!(
                "managed worker result already exists at {}",
                result_path.display()
            ));
        }
        let log_root = workspace
            .scenario_root()
            .join(format!("{}-logs", case.as_str()));
        fs::create_dir_all(&log_root)
            .map_err(|error| format!("create managed worker log directory: {error}"))?;
        let stdout_path = log_root.join("stdout.log");
        let stderr_path = log_root.join("stderr.log");
        let stdout = File::create(&stdout_path)
            .map_err(|error| format!("create managed worker stdout log: {error}"))?;
        let stderr = File::create(&stderr_path)
            .map_err(|error| format!("create managed worker stderr log: {error}"))?;

        let mut command = Command::new(
            std::env::current_exe()
                .map_err(|error| format!("resolve managed worker test binary: {error}"))?,
        );
        command
            .args([
                "--exact",
                case.helper_name(),
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(WORKER_ROOT_ENV, workspace.working_root())
            .env(WORKER_RESULT_ENV, &result_path)
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(stderr));
        let process = self
            .processes
            .spawn(format!("managed-{}-worker", case.as_str()), &mut command)?;
        let status = self.processes.wait_for_exit(process, WORKER_TIMEOUT)?;
        if !status.success() {
            return Err(format!(
                "managed {} worker failed with {status}\nstdout:\n{}\nstderr:\n{}",
                case.as_str(),
                fs::read_to_string(&stdout_path).unwrap_or_default(),
                fs::read_to_string(&stderr_path).unwrap_or_default(),
            ));
        }

        read_strict_result(&result_path, workspace.working_root(), case)
    }

    pub(super) fn finish(mut self) {
        let terminate = self.processes.terminate_all();
        assert!(
            terminate.failures.is_empty(),
            "managed worker termination failed: {:?}",
            terminate.failures
        );
        let reap = self.processes.reap_all();
        assert!(
            reap.failures.is_empty(),
            "managed worker reaping failed: {:?}",
            reap.failures
        );
        assert!(
            self.processes.all_reaped(),
            "managed child and descendants must be reaped before fixture removal"
        );
        let workspace = self
            .workspace
            .take()
            .expect("managed worker workspace must remain installed");
        let scenario_root = workspace.scenario_root().to_owned();
        workspace
            .remove()
            .expect("remove managed worker workspace after reaping");
        assert!(!scenario_root.exists());
        self.identity
            .validate_current_source()
            .expect("managed fixture source must remain byte-for-byte immutable");
        self.finished = true;
    }
}

impl Drop for ManagedWorkerScenario {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let reaped = self.processes.emergency_cleanup();
        if let Some(workspace) = self.workspace.take() {
            if reaped {
                let _ = workspace.remove();
            } else {
                std::mem::forget(workspace);
            }
        }
    }
}

fn read_strict_result(
    result_path: &Path,
    working_root: &Path,
    expected_case: ManagedWorkerCase,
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
    artifact.validate_header(expected_case)?;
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

pub(super) fn worker_paths() -> (PathBuf, PathBuf) {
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
    (root, result)
}

pub(super) fn publish_worker_result(path: &Path, artifact: &ManagedWorkerArtifact) {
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
