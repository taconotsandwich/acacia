use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

use toml::Value;

use super::{process::ProcessGuard, product_support as support};

const SAMPLE_PROJECT: &str = "sample-2d-minimal";
const BUILD_TIMEOUT: Duration = Duration::from_secs(900);

pub(super) struct CargoLockSnapshot {
    path: PathBuf,
    bytes: Vec<u8>,
}

impl CargoLockSnapshot {
    pub(super) fn capture(workspace: &Path) -> Self {
        let path = workspace.join("Cargo.lock");
        let bytes = fs::read(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
        Self { path, bytes }
    }

    pub(super) fn assert_unchanged(&self) {
        let current = fs::read(&self.path).unwrap_or_else(|error| panic!("read {}: {error}", self.path.display()));
        assert_eq!(current, self.bytes, "export test modified {}", self.path.display());
    }
}

/// Stage the fixture import worker beside the `acacia` binary under test so
/// CLI invocations resolve it through the normal shipped sibling layout.
pub(super) fn stage_cli_import_worker() {
    let source = PathBuf::from(
        std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
            .expect("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the fixture import worker"),
    );
    let destination = PathBuf::from(env!("CARGO_BIN_EXE_acacia"))
        .with_file_name(format!("acacia-import-worker{}", std::env::consts::EXE_SUFFIX));
    if destination.exists()
        && let (Ok(source_canonical), Ok(destination_canonical)) =
            (fs::canonicalize(&source), fs::canonicalize(&destination))
        && source_canonical == destination_canonical
    {
        return;
    }
    let parent = destination.parent().expect("CLI binary has a parent directory");
    static NONCE: AtomicUsize = AtomicUsize::new(0);
    let nonce = NONCE.fetch_add(1, Ordering::Relaxed);
    let staging = parent.join(format!(".acacia-import-worker-{}-{nonce}.tmp", std::process::id()));
    if let Err(error) = fs::copy(&source, &staging) {
        let _ = fs::remove_file(&staging);
        panic!("stage import worker {}: {error}", source.display());
    }
    if let Err(error) = fs::rename(&staging, &destination) {
        let _ = fs::remove_file(&staging);
        panic!("stage import worker {}: {error}", source.display());
    }
}

/// Copy `samples/sample-2d-minimal` into an isolated staging directory and append
/// target window/platform engine packages in the copied manifest.
pub(super) fn stage_sample_2d(staging_name: &str, extra_packages: &[&str]) -> (tempfile::TempDir, PathBuf) {
    let staged = support::staging_directory(staging_name);
    let source = support::workspace_root().join("samples").join(SAMPLE_PROJECT);
    let project = staged.path().join(SAMPLE_PROJECT);
    support::copy_dir_recursive(&source, &project);

    let manifest_path = project.join("acacia.toml");
    let manifest_source =
        fs::read_to_string(&manifest_path).unwrap_or_else(|error| panic!("read {}: {error}", manifest_path.display()));
    let mut manifest: Value =
        toml::from_str(&manifest_source).unwrap_or_else(|error| panic!("parse {}: {error}", manifest_path.display()));
    let enabled = manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .expect("[engine.packages].enabled array in sample manifest");
    for package in extra_packages {
        if !enabled.iter().any(|entry| entry.as_str() == Some(*package)) {
            enabled.push(Value::String((*package).to_owned()));
        }
    }
    fs::write(
        &manifest_path,
        toml::to_string_pretty(&manifest).expect("serialize staged manifest"),
    )
    .unwrap_or_else(|error| panic!("write {}: {error}", manifest_path.display()));

    (staged, project)
}

pub(super) fn sample_project_name() -> &'static str {
    SAMPLE_PROJECT
}

pub(super) fn run_acacia_build(project: &Path, extra_args: &[&str], log_dir: &Path) -> String {
    let mut args = vec![
        OsString::from("build"),
        OsString::from("--project"),
        project.as_os_str().to_owned(),
    ];
    args.extend(extra_args.iter().map(OsString::from));

    let mut command = Command::new(env!("CARGO_BIN_EXE_acacia"));
    // Inherited CARGO_BUILD_TARGET overrides host-default artifact resolution inside `acacia build`.
    command.env_remove("CARGO_BUILD_TARGET").args(&args);

    let mut child = ProcessGuard::spawn_command(
        command,
        Path::new(env!("CARGO_BIN_EXE_acacia")),
        project,
        log_dir,
        "acacia-build",
        &[],
    );
    let status = child
        .wait_timeout(BUILD_TIMEOUT)
        .unwrap_or_else(|| panic!("acacia build timed out after {BUILD_TIMEOUT:?}\n{}", child.logs()));
    let logs = child.logs();
    assert!(status.success(), "acacia build {args:?} failed with {status}\n{logs}");
    logs
}
