use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use acacia_dev_support::WorkspaceRootError;

use crate::test_artifacts::{ArtifactError, CargoArtifactSelector, capture_cargo_artifacts, publish_executable};

#[derive(Debug, thiserror::Error)]
pub enum ImportArtifactError {
    #[error("{command} requires exactly the staged source {IMPORT_FIXTURE_WORKER}; received {received:?}")]
    UnexpectedArgs {
        command: &'static str,
        received: Vec<String>,
    },
    #[error("{0}")]
    WorkspaceRoot(#[from] WorkspaceRootError),
    #[error("{STEP_ENV}: {0}")]
    ReadStepEnv(#[source] std::env::VarError),
    #[error("{STEP_ENV} is not a JSON object of strings: {0}")]
    ParseStepEnv(#[source] serde_json::Error),
    #[error("{0}")]
    Artifact(#[from] ArtifactError),
    #[error("{label} build reported {count} executables for {expected:?}")]
    UnexpectedHostCount {
        label: String,
        count: usize,
        expected: Vec<String>,
    },
    #[error("{label} {} has no directory to stage beside", path.display())]
    HostMissingDirectory { label: String, path: PathBuf },
    #[error("{label} has no libtest host directory to stage into")]
    NoHostDirectories { label: String },
    #[error("{label} is missing beside its libtest host at {}: {source}", path.display())]
    MissingStagedWorker {
        label: String,
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{label} {} is not a nonempty regular file", path.display())]
    InvalidStagedWorker { label: String, path: PathBuf },
    #[error("{label} {} is not executable", path.display())]
    StagedWorkerNotExecutable { label: String, path: PathBuf },
}

#[cfg(windows)]
pub const IMPORT_FIXTURE_WORKER: &str = "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker.exe";
#[cfg(not(windows))]
pub const IMPORT_FIXTURE_WORKER: &str = "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker";
pub const IMPORT_FIXTURE_WORKER_BUILD_ARGS: &[&str] = &[
    "build",
    "-p",
    "acacia-import",
    "--bin",
    "acacia-import-worker",
    "--features",
    "import-worker-fixtures",
];

// A check run with --env hands its producers the chosen steps' variables as
// one JSON object, such as coverage's target folder and instrumentation.
const STEP_ENV: &str = "ACACIA_CHECK_STEP_ENV";

const CORECLR_FIXTURE_LABEL: &str = "CoreCLR import fixture worker";
const BUILD_FIXTURE_LABEL: &str = "acacia-build import fixture worker";

// The product resolves the worker only as a sibling of the running host
// executable, so every CoreCLR libtest host needs its own staged copy. Each
// package's hosts build in their own cargo call, as the verify recipes run
// them: one call over both packages would unify their features into a build
// that no recipe runs.
pub const CORECLR_LIBTEST_HOSTS: &[(&str, &[&str])] = &[
    ("acacia-editor-runtime", &["scripted_play"]),
    ("acacia-play-child", &["integration"]),
];

fn coreclr_libtest_host_artifacts<'a>(hosts: &'a [&'a str]) -> CargoArtifactSelector<'a> {
    CargoArtifactSelector {
        label: "CoreCLR libtest host",
        target_names: hosts,
        target_kind: "test",
        test_profile: true,
    }
}

// The same sibling rule binds the acacia-build library test host, whose
// end-to-end product builds shell out to the import worker.
const BUILD_LIBTEST_HOSTS: &[&str] = &["acacia_build"];

const BUILD_LIBTEST_HOST_ARTIFACTS: CargoArtifactSelector<'static> = CargoArtifactSelector {
    label: "acacia-build libtest host",
    target_names: BUILD_LIBTEST_HOSTS,
    target_kind: "lib",
    test_profile: true,
};

pub fn provision_coreclr_import_fixture(args: Vec<String>) -> Result<(), ImportArtifactError> {
    require_staged_source("coreclr-import-fixture", &args)?;
    let root = acacia_dev_support::workspace_root()?;
    let step_env = step_environment()?;
    let mut directories = BTreeSet::new();
    for &(package, hosts) in CORECLR_LIBTEST_HOSTS {
        let mut command = locate_coreclr_libtest_hosts(&root, &step_env, package, hosts);
        directories.extend(libtest_host_directories(
            &coreclr_libtest_host_artifacts(hosts),
            &mut command,
        )?);
    }
    publish_worker_siblings(CORECLR_FIXTURE_LABEL, &root.join(IMPORT_FIXTURE_WORKER), &directories)
}

pub fn provision_build_import_fixture(args: Vec<String>) -> Result<(), ImportArtifactError> {
    require_staged_source("build-import-fixture", &args)?;
    let root = acacia_dev_support::workspace_root()?;
    let mut command = locate_build_libtest_hosts(&root, &step_environment()?);
    let directories = libtest_host_directories(&BUILD_LIBTEST_HOST_ARTIFACTS, &mut command)?;
    publish_worker_siblings(BUILD_FIXTURE_LABEL, &root.join(IMPORT_FIXTURE_WORKER), &directories)
}

fn require_staged_source(command: &'static str, args: &[String]) -> Result<(), ImportArtifactError> {
    if args.iter().map(String::as_str).collect::<Vec<_>>() == [IMPORT_FIXTURE_WORKER] {
        Ok(())
    } else {
        Err(ImportArtifactError::UnexpectedArgs {
            command,
            received: args.to_vec(),
        })
    }
}

fn libtest_host_directories(
    selector: &CargoArtifactSelector<'_>,
    command: &mut Command,
) -> Result<BTreeSet<PathBuf>, ImportArtifactError> {
    let hosts = capture_cargo_artifacts(selector.label, selector, command)?;
    if hosts.len() != selector.target_names.len() {
        return Err(ImportArtifactError::UnexpectedHostCount {
            label: selector.label.to_owned(),
            count: hosts.len(),
            expected: selector.target_names.iter().map(|name| (*name).to_owned()).collect(),
        });
    }
    let mut directories = BTreeSet::new();
    for host in hosts {
        let directory = host.parent().ok_or_else(|| ImportArtifactError::HostMissingDirectory {
            label: selector.label.to_owned(),
            path: host.clone(),
        })?;
        directories.insert(directory.to_path_buf());
    }
    Ok(directories)
}

fn step_environment() -> Result<BTreeMap<String, String>, ImportArtifactError> {
    match std::env::var(STEP_ENV) {
        Ok(json) => parse_step_environment(&json),
        Err(std::env::VarError::NotPresent) => Ok(BTreeMap::new()),
        Err(error) => Err(ImportArtifactError::ReadStepEnv(error)),
    }
}

fn parse_step_environment(json: &str) -> Result<BTreeMap<String, String>, ImportArtifactError> {
    serde_json::from_str(json).map_err(ImportArtifactError::ParseStepEnv)
}

// Cargo, not this harness, decides where a libtest host lands. Building under
// the chosen steps' variables and without the target, as the shared Just
// environment policy runs the executing steps, makes it answer for the exact
// directory those steps will run from.
fn host_cargo_test(root: &Path, step_env: &BTreeMap<String, String>) -> Command {
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .envs(step_env)
        .env_remove("CARGO_BUILD_TARGET")
        .arg("test");
    command
}

fn locate_coreclr_libtest_hosts(
    root: &Path,
    step_env: &BTreeMap<String, String>,
    package: &str,
    hosts: &[&str],
) -> Command {
    let mut command = host_cargo_test(root, step_env);
    command.args(["-p", package]);
    for &host in hosts {
        command.args(["--test", host]);
    }
    command.args(["--no-run", "--message-format=json-render-diagnostics"]);
    command
}

fn locate_build_libtest_hosts(root: &Path, step_env: &BTreeMap<String, String>) -> Command {
    let mut command = host_cargo_test(root, step_env);
    command.args([
        "-p",
        "acacia-build",
        "--lib",
        "--no-run",
        "--message-format=json-render-diagnostics",
    ]);
    command
}

fn publish_worker_siblings(
    label: &str,
    source: &Path,
    directories: &BTreeSet<PathBuf>,
) -> Result<(), ImportArtifactError> {
    if directories.is_empty() {
        return Err(ImportArtifactError::NoHostDirectories {
            label: label.to_owned(),
        });
    }
    for directory in directories {
        let destination = worker_sibling(directory);
        publish_executable(label, source, &destination)?;
        confirm_staged_worker(label, &destination)?;
    }
    Ok(())
}

/// Where producers stage the import worker beside the test executables in
/// `directory`: the product finds it only as a sibling of the running one.
pub fn worker_sibling(directory: &Path) -> PathBuf {
    directory.join(format!("acacia-import-worker{}", std::env::consts::EXE_SUFFIX))
}

fn confirm_staged_worker(label: &str, destination: &Path) -> Result<(), ImportArtifactError> {
    let metadata = fs::metadata(destination).map_err(|source| ImportArtifactError::MissingStagedWorker {
        label: label.to_owned(),
        path: destination.to_path_buf(),
        source,
    })?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(ImportArtifactError::InvalidStagedWorker {
            label: label.to_owned(),
            path: destination.to_path_buf(),
        });
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        if metadata.permissions().mode() & 0o111 == 0 {
            return Err(ImportArtifactError::StagedWorkerNotExecutable {
                label: label.to_owned(),
                path: destination.to_path_buf(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/import_artifacts/mod.rs"]
mod tests;
