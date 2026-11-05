use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use crate::test_artifacts::{capture_cargo_artifacts, publish_executable, CargoArtifactSelector};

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

const CORECLR_FIXTURE_LABEL: &str = "CoreCLR import fixture worker";
const BUILD_FIXTURE_LABEL: &str = "acacia-build import fixture worker";

// The product resolves the worker only as a sibling of the running host
// executable, so every CoreCLR libtest host needs its own staged copy. Each
// package's hosts build in their own cargo call, as the verify recipes run
// them: one call over both packages would unify their features into a build
// that no recipe runs.
const CORECLR_LIBTEST_HOSTS: &[(&str, &[&str])] = &[
    (
        "acacia-editor-runtime",
        &["input_injection", "runtime_api_probe", "scripted_play"],
    ),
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

pub(crate) fn provision_coreclr_import_fixture(args: Vec<String>) -> Result<(), String> {
    require_staged_source("coreclr-import-fixture", &args)?;
    let root = acacia_dev_support::workspace_root()?;
    let mut directories = BTreeSet::new();
    for &(package, hosts) in CORECLR_LIBTEST_HOSTS {
        let mut command = locate_coreclr_libtest_hosts(&root, package, hosts);
        directories.extend(libtest_host_directories(
            &coreclr_libtest_host_artifacts(hosts),
            &mut command,
        )?);
    }
    publish_worker_siblings(
        CORECLR_FIXTURE_LABEL,
        &root.join(IMPORT_FIXTURE_WORKER),
        &directories,
    )
}

pub(crate) fn provision_build_import_fixture(args: Vec<String>) -> Result<(), String> {
    require_staged_source("build-import-fixture", &args)?;
    let root = acacia_dev_support::workspace_root()?;
    let mut command = locate_build_libtest_hosts(&root);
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

// Cargo, not this harness, decides where a libtest host lands; removing the
// target, as the verify recipes' `env -u CARGO_BUILD_TARGET` does for the
// executing steps, makes it answer for the exact directory those steps will
// run from.
fn host_cargo_test(root: &Path) -> Command {
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .env_remove("CARGO_BUILD_TARGET")
        .arg("test");
    command
}

fn locate_coreclr_libtest_hosts(root: &Path, package: &str, hosts: &[&str]) -> Command {
    let mut command = host_cargo_test(root);
    command.args(["-p", package]);
    for &host in hosts {
        command.args(["--test", host]);
    }
    command.args(["--no-run", "--message-format=json-render-diagnostics"]);
    command
}

fn locate_build_libtest_hosts(root: &Path) -> Command {
    let mut command = host_cargo_test(root);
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
