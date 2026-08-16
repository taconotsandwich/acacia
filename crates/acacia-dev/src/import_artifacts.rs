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
    "mixed_scripted_play",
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
    command.args(["-p", "acacia-editor-runtime"]);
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
mod tests {
    use super::*;

    use crate::verify::{coreclr_steps, dogfood_runtime_steps};

    fn staged_source(directory: &Path) -> PathBuf {
        let source = directory.join("acacia-import-worker");
        fs::write(&source, b"import worker").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;

            let mut permissions = source.metadata().unwrap().permissions();
            permissions.set_mode(0o755);
            fs::set_permissions(&source, permissions).unwrap();
        }
        source
    }

    fn pinned_command_arguments(command: Result<Command, String>) -> Option<Vec<String>> {
        let Some(target) = current_host_triple() else {
            assert!(
                command.is_err(),
                "an unmodeled host must refuse to stage instead of guessing a directory"
            );
            return None;
        };
        let command = command.unwrap();
        let environment = command
            .get_envs()
            .map(|(key, value)| {
                (
                    key.to_string_lossy().into_owned(),
                    value.map(|value| value.to_string_lossy().into_owned()),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            environment,
            [("CARGO_BUILD_TARGET".to_owned(), Some(target.to_owned()))]
        );
        assert_eq!(command.get_current_dir(), Some(Path::new("/workspace")));
        Some(
            command
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn the_locate_command_pins_the_libtest_host_target() {
        let Some(args) =
            pinned_command_arguments(locate_coreclr_libtest_hosts(Path::new("/workspace")))
        else {
            return;
        };
        assert_eq!(
            args,
            [
                "test",
                "-p",
                "acacia-editor-runtime",
                "--test",
                "input_injection",
                "--test",
                "mixed_scripted_play",
                "--test",
                "runtime_api_probe",
                "--test",
                "scripted_play",
                "--no-run",
                "--message-format=json-render-diagnostics",
            ]
        );

        let Some(args) =
            pinned_command_arguments(locate_build_libtest_hosts(Path::new("/workspace")))
        else {
            return;
        };
        assert_eq!(
            args,
            [
                "test",
                "-p",
                "acacia-build",
                "--lib",
                "--no-run",
                "--message-format=json-render-diagnostics",
            ]
        );
        assert_eq!(
            (
                BUILD_LIBTEST_HOST_ARTIFACTS.target_kind,
                BUILD_LIBTEST_HOST_ARTIFACTS.test_profile,
            ),
            ("lib", true)
        );
    }

    #[test]
    fn the_worker_is_published_beside_every_libtest_host() {
        let directory = tempfile::tempdir().unwrap();
        let source = staged_source(directory.path());
        let hosts = BTreeSet::from([
            directory.path().join("deps"),
            directory.path().join("other"),
        ]);

        publish_worker_siblings(CORECLR_FIXTURE_LABEL, &source, &hosts).unwrap();

        for host in &hosts {
            assert_eq!(fs::read(worker_sibling(host)).unwrap(), b"import worker");
        }
    }

    #[test]
    fn publication_fails_when_the_worker_cannot_reach_its_sibling() {
        let directory = tempfile::tempdir().unwrap();
        let source = staged_source(directory.path());
        assert!(publish_worker_siblings(CORECLR_FIXTURE_LABEL, &source, &BTreeSet::new()).is_err());
        assert!(publish_worker_siblings(
            CORECLR_FIXTURE_LABEL,
            &directory.path().join("absent"),
            &BTreeSet::from([directory.path().join("deps")])
        )
        .is_err());
        assert!(
            confirm_staged_worker(CORECLR_FIXTURE_LABEL, &directory.path().join("absent")).is_err()
        );
        let empty = directory.path().join("empty");
        fs::write(&empty, []).unwrap();
        assert!(confirm_staged_worker(CORECLR_FIXTURE_LABEL, &empty).is_err());
    }

    #[test]
    fn coreclr_fixture_command_requires_its_exact_source() {
        assert!(provision_coreclr_import_fixture(Vec::new()).is_err());
        assert!(provision_coreclr_import_fixture(vec!["unexpected".to_owned()]).is_err());
        assert!(provision_coreclr_import_fixture(vec![
            IMPORT_FIXTURE_WORKER.to_owned(),
            "target/guessed/deps/acacia-import-worker".to_owned(),
        ])
        .is_err());
    }

    #[test]
    fn build_fixture_command_requires_its_exact_source() {
        let rejected = provision_build_import_fixture(Vec::new()).unwrap_err();
        assert!(rejected.contains("build-import-fixture"), "{rejected}");
        assert!(provision_build_import_fixture(vec!["unexpected".to_owned()]).is_err());
        assert!(provision_build_import_fixture(vec![
            IMPORT_FIXTURE_WORKER.to_owned(),
            "target/guessed/deps/acacia-import-worker".to_owned(),
        ])
        .is_err());
        assert!(
            require_staged_source("build-import-fixture", &[IMPORT_FIXTURE_WORKER.to_owned()])
                .is_ok()
        );
    }

    #[test]
    fn every_staged_host_is_a_libtest_host_of_the_coreclr_tiers() {
        let mut hosts = BTreeSet::new();
        for step in coreclr_steps().into_iter().chain(dogfood_runtime_steps()) {
            if !step
                .args
                .starts_with(&["test", "-p", "acacia-editor-runtime"])
            {
                continue;
            }
            let index = step
                .args
                .iter()
                .position(|arg| *arg == "--test")
                .unwrap_or_else(|| panic!("{} names no cargo test target", step.id.as_str()));
            hosts.insert(step.args[index + 1]);
        }
        assert_eq!(
            hosts,
            CORECLR_LIBTEST_HOSTS
                .iter()
                .copied()
                .collect::<BTreeSet<_>>()
        );
    }
}
