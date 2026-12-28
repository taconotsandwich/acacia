use std::{
    ffi::OsString,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
    time::{Duration, Instant},
};

use toml::Value;

use super::{process::ProcessGuard, support};

const SAMPLE_PROJECT: &str = "sample-2d-minimal";
const BUILD_TIMEOUT: Duration = Duration::from_secs(900);
const BUILD_LOG_READ_INTERVAL: Duration = Duration::from_millis(100);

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

/// Copy `samples/sample-2d-minimal` into an isolated staging directory and append
/// target window/platform engine packages in the copied manifest.
pub(super) fn stage_sample_2d(staging_name: &str, extra_packages: &[&str]) -> (tempfile::TempDir, PathBuf) {
    let staged = support::staging_directory(staging_name);
    let source = support::workspace_root().join("samples").join(SAMPLE_PROJECT);
    let project = staged.path().join(SAMPLE_PROJECT);
    support::copy_dir_recursive(&source, &project);

    let manifest_path = acacia_project::manifest::find_project_manifest(std::path::Path::new(&project)).unwrap();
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
    let status = wait_showing_stages(&mut child, BUILD_TIMEOUT)
        .unwrap_or_else(|| panic!("acacia build timed out after {BUILD_TIMEOUT:?}\n{}", child.logs()));
    let logs = child.logs();
    assert!(status.success(), "acacia build {args:?} failed with {status}\n{logs}");
    logs
}

/// Waits for the build as [`ProcessGuard::wait_timeout`] does and writes each
/// line of its stderr log to this process's stderr as the build writes it.
/// The build names its stages there, and the step runner reads them to keep
/// the build's time out of the step's timeout; in the log file alone it would
/// see none. The write goes to stderr itself, which libtest does not capture.
pub(super) fn wait_showing_stages(child: &mut ProcessGuard, timeout: Duration) -> Option<ExitStatus> {
    let deadline = Instant::now() + timeout;
    let mut log = fs::File::open(&child.stderr_path)
        .unwrap_or_else(|error| panic!("open {}: {error}", child.stderr_path.display()));
    let mut unwritten = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let status = child.wait_timeout(BUILD_LOG_READ_INTERVAL.min(left));
        log.read_to_end(&mut unwritten)
            .unwrap_or_else(|error| panic!("read {}: {error}", child.stderr_path.display()));
        let ended = status.is_some() || left.is_zero();
        // A line is written whole, so two builds at once never mix theirs.
        let whole = match unwritten.iter().rposition(|&byte| byte == b'\n') {
            _ if ended => unwritten.len(),
            Some(end) => end + 1,
            None => 0,
        };
        std::io::stderr()
            .lock()
            .write_all(&unwritten[..whole])
            .expect("write the build's stderr to the test's stderr");
        unwritten.drain(..whole);
        if ended {
            return status;
        }
    }
}
