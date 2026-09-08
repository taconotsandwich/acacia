use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use crate::test_artifacts::{capture_cargo_artifacts, publish_executable, CargoArtifactSelector};
use crate::verify::current_host_triple;

#[cfg(windows)]
pub(crate) const IMPORT_FIXTURE_WORKER: &str =
    "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker.exe";
#[cfg(not(windows))]
pub(crate) const IMPORT_FIXTURE_WORKER: &str =
    "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker";
pub(crate) const IMPORT_FIXTURE_WORKER_BUILD_ARGS: &[&str] = &[
    "build",
    "-p",
    "acacia-import",
    "--bin",
    "acacia-import-worker",
    "--features",
    "import-worker-fixtures",
];

const IMPORT_FIXTURE_WORKER_ARTIFACT: CargoArtifactSelector<'static> = CargoArtifactSelector {
    label: "sample inspection import fixture worker",
    target_names: &["acacia-import-worker"],
    target_kind: "bin",
    test_profile: false,
};

const CORECLR_FIXTURE_LABEL: &str = "CoreCLR import fixture worker";
const BUILD_FIXTURE_LABEL: &str = "acacia-build import fixture worker";

pub(crate) fn build_import_fixture_worker(root: &Path) -> Result<PathBuf, String> {
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .args(IMPORT_FIXTURE_WORKER_BUILD_ARGS)
        .arg("--message-format=json-render-diagnostics");
    let workers = capture_cargo_artifacts(
        IMPORT_FIXTURE_WORKER_ARTIFACT.label,
        &IMPORT_FIXTURE_WORKER_ARTIFACT,
        &mut command,
    )?;
    if workers.len() != 1 {
        return Err(format!(
            "sample inspection import fixture worker build reported {} executables",
            workers.len()
        ));
    }
    let worker = workers.into_iter().next().expect("length checked");
    confirm_staged_worker("sample inspection import fixture worker", &worker)?;
    fs::canonicalize(&worker).map_err(|error| {
        format!(
            "resolve import fixture worker {}: {error}",
            worker.display()
        )
    })
}

// The product resolves the worker only as a sibling of the running host
// executable, so every CoreCLR libtest host needs its own staged copy.
const CORECLR_LIBTEST_HOSTS: &[&str] = &[
    "input_injection",
    "project_play",
    "runtime_api_probe",
    "scripted_play",
];

const CORECLR_LIBTEST_HOST_ARTIFACTS: CargoArtifactSelector<'static> = CargoArtifactSelector {
    label: "CoreCLR libtest host",
    target_names: CORECLR_LIBTEST_HOSTS,
    target_kind: "test",
    test_profile: true,
};

// The same sibling rule binds the acacia-build library test host, whose
// end-to-end product builds shell out to the import worker.
const BUILD_LIBTEST_HOSTS: &[&str] = &["acacia_build"];

const BUILD_LIBTEST_HOST_ARTIFACTS: CargoArtifactSelector<'static> = CargoArtifactSelector {
    label: "acacia-build libtest host",
    target_names: BUILD_LIBTEST_HOSTS,
    target_kind: "lib",
    test_profile: true,
};

pub(crate) fn provision_coreclr_import_fixture(args: Vec<String>) -> Result<(), String> {
    require_staged_source("coreclr-import-fixture", &args)?;
    let root = super::workspace_root()?;
    let mut command = locate_coreclr_libtest_hosts(&root)?;
    let directories = libtest_host_directories(&CORECLR_LIBTEST_HOST_ARTIFACTS, &mut command)?;
    publish_worker_siblings(
        CORECLR_FIXTURE_LABEL,
        &root.join(IMPORT_FIXTURE_WORKER),
        &directories,
    )
}

pub(crate) fn provision_build_import_fixture(args: Vec<String>) -> Result<(), String> {
    require_staged_source("build-import-fixture", &args)?;
    let root = super::workspace_root()?;
    let mut command = locate_build_libtest_hosts(&root)?;
    let directories = libtest_host_directories(&BUILD_LIBTEST_HOST_ARTIFACTS, &mut command)?;
    publish_worker_siblings(
        BUILD_FIXTURE_LABEL,
        &root.join(IMPORT_FIXTURE_WORKER),
        &directories,
    )
}

fn require_staged_source(command: &str, args: &[String]) -> Result<(), String> {
    if args.iter().map(String::as_str).collect::<Vec<_>>() == [IMPORT_FIXTURE_WORKER] {
        Ok(())
    } else {
        Err(format!(
            "{command} requires exactly the staged source {IMPORT_FIXTURE_WORKER}; received {args:?}"
        ))
    }
}

fn libtest_host_directories(
    selector: &CargoArtifactSelector<'_>,
    command: &mut Command,
) -> Result<BTreeSet<PathBuf>, String> {
    let hosts = capture_cargo_artifacts(selector.label, selector, command)?;
    if hosts.len() != selector.target_names.len() {
        return Err(format!(
            "{} build reported {} executables for {:?}",
            selector.label,
            hosts.len(),
            selector.target_names
        ));
    }
    let mut directories = BTreeSet::new();
    for host in hosts {
        let directory = host.parent().ok_or_else(|| {
            format!(
                "{} {} has no directory to stage beside",
                selector.label,
                host.display()
            )
        })?;
        directories.insert(directory.to_path_buf());
    }
    Ok(directories)
}

// Cargo, not this harness, decides where a libtest host lands; the same host
// pin `verify::step` puts on the executing steps makes it answer for the exact
// directory those steps will run from.
fn host_pinned_cargo_test(label: &str, root: &Path) -> Result<Command, String> {
    let target = current_host_triple().ok_or_else(|| {
        format!(
            "{label} fixture provisioning is unsupported on {} {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        )
    })?;
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .env("CARGO_BUILD_TARGET", target)
        .arg("test");
    Ok(command)
}

fn locate_coreclr_libtest_hosts(root: &Path) -> Result<Command, String> {
    let mut command = host_pinned_cargo_test("CoreCLR", root)?;
    command.args(["-p", "acacia-editor-runtime", "-p", "acacia-play-child"]);
    for &host in CORECLR_LIBTEST_HOSTS {
        command.args(["--test", host]);
    }
    command.args(["--no-run", "--message-format=json-render-diagnostics"]);
    Ok(command)
}

fn locate_build_libtest_hosts(root: &Path) -> Result<Command, String> {
    let mut command = host_pinned_cargo_test("acacia-build", root)?;
    command.args([
        "-p",
        "acacia-build",
        "--lib",
        "--no-run",
        "--message-format=json-render-diagnostics",
    ]);
    Ok(command)
}

fn publish_worker_siblings(
    label: &str,
    source: &Path,
    directories: &BTreeSet<PathBuf>,
) -> Result<(), String> {
    if directories.is_empty() {
        return Err(format!(
            "{label} has no libtest host directory to stage into"
        ));
    }
    for directory in directories {
        let destination = worker_sibling(directory);
        publish_executable(label, source, &destination)?;
        confirm_staged_worker(label, &destination)?;
    }
    Ok(())
}

fn worker_sibling(directory: &Path) -> PathBuf {
    directory.join(format!(
        "acacia-import-worker{}",
        std::env::consts::EXE_SUFFIX
    ))
}

fn confirm_staged_worker(label: &str, destination: &Path) -> Result<(), String> {
    let metadata = fs::metadata(destination).map_err(|error| {
        format!(
            "{label} is missing beside its libtest host at {}: {error}",
            destination.display()
        )
    })?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(format!(
            "{label} {} is not a nonempty regular file",
            destination.display()
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        if metadata.permissions().mode() & 0o111 == 0 {
            return Err(format!(
                "{label} {} is not executable",
                destination.display()
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/import_artifacts/mod.rs"]
mod tests;
