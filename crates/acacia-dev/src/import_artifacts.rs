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

const FIXTURE_LABEL: &str = "CoreCLR import fixture worker";

// The product resolves the worker only as a sibling of the running host
// executable, so every CoreCLR libtest host needs its own staged copy.
const CORECLR_LIBTEST_HOSTS: &[&str] = &["input_injection", "runtime_api_probe", "scripted_play"];

const CORECLR_LIBTEST_HOST_ARTIFACTS: CargoArtifactSelector<'static> = CargoArtifactSelector {
    label: "CoreCLR libtest host",
    target_names: CORECLR_LIBTEST_HOSTS,
    target_kind: "test",
    test_profile: true,
};

pub(crate) fn provision_coreclr_import_fixture(args: Vec<String>) -> Result<(), String> {
    if args.iter().map(String::as_str).collect::<Vec<_>>() != [IMPORT_FIXTURE_WORKER] {
        return Err(format!(
            "coreclr-import-fixture requires exactly the staged source {IMPORT_FIXTURE_WORKER}; received {args:?}"
        ));
    }
    let root = super::workspace_root()?;
    let directories = coreclr_libtest_host_directories(&root)?;
    publish_worker_siblings(&root.join(IMPORT_FIXTURE_WORKER), &directories)
}

fn coreclr_libtest_host_directories(root: &Path) -> Result<BTreeSet<PathBuf>, String> {
    let mut command = locate_coreclr_libtest_hosts(root)?;
    let hosts = capture_cargo_artifacts(
        "CoreCLR libtest host",
        &CORECLR_LIBTEST_HOST_ARTIFACTS,
        &mut command,
    )?;
    if hosts.len() != CORECLR_LIBTEST_HOSTS.len() {
        return Err(format!(
            "CoreCLR libtest host build reported {} executables for {CORECLR_LIBTEST_HOSTS:?}",
            hosts.len()
        ));
    }
    let mut directories = BTreeSet::new();
    for host in hosts {
        let directory = host.parent().ok_or_else(|| {
            format!(
                "CoreCLR libtest host {} has no directory to stage beside",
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
fn locate_coreclr_libtest_hosts(root: &Path) -> Result<Command, String> {
    let target = current_host_triple().ok_or_else(|| {
        format!(
            "CoreCLR fixture provisioning is unsupported on {} {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        )
    })?;
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .env("CARGO_BUILD_TARGET", target)
        .args(["test", "-p", "acacia-editor-runtime"]);
    for &host in CORECLR_LIBTEST_HOSTS {
        command.args(["--test", host]);
    }
    command.args(["--no-run", "--message-format=json-render-diagnostics"]);
    Ok(command)
}

fn publish_worker_siblings(source: &Path, directories: &BTreeSet<PathBuf>) -> Result<(), String> {
    if directories.is_empty() {
        return Err(
            "CoreCLR libtest hosts named no directory to stage the import worker into".to_owned(),
        );
    }
    for directory in directories {
        let destination = worker_sibling(directory);
        publish_executable(FIXTURE_LABEL, source, &destination)?;
        confirm_staged_worker(&destination)?;
    }
    Ok(())
}

fn worker_sibling(directory: &Path) -> PathBuf {
    directory.join(format!(
        "acacia-import-worker{}",
        std::env::consts::EXE_SUFFIX
    ))
}

fn confirm_staged_worker(destination: &Path) -> Result<(), String> {
    let metadata = fs::metadata(destination).map_err(|error| {
        format!(
            "{FIXTURE_LABEL} is missing beside its libtest host at {}: {error}",
            destination.display()
        )
    })?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(format!(
            "{FIXTURE_LABEL} {} is not a nonempty regular file",
            destination.display()
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        if metadata.permissions().mode() & 0o111 == 0 {
            return Err(format!(
                "{FIXTURE_LABEL} {} is not executable",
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

    #[test]
    fn the_locate_command_pins_the_libtest_host_target() {
        let command = locate_coreclr_libtest_hosts(Path::new("/workspace"));
        let Some(target) = current_host_triple() else {
            assert!(
                command.is_err(),
                "an unmodeled host must refuse to stage instead of guessing a directory"
            );
            return;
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
        let args = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(
            args,
            [
                "test",
                "-p",
                "acacia-editor-runtime",
                "--test",
                "input_injection",
                "--test",
                "runtime_api_probe",
                "--test",
                "scripted_play",
                "--no-run",
                "--message-format=json-render-diagnostics",
            ]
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

        publish_worker_siblings(&source, &hosts).unwrap();

        for host in &hosts {
            assert_eq!(fs::read(worker_sibling(host)).unwrap(), b"import worker");
        }
    }

    #[test]
    fn publication_fails_when_the_worker_cannot_reach_its_sibling() {
        let directory = tempfile::tempdir().unwrap();
        let source = staged_source(directory.path());
        assert!(publish_worker_siblings(&source, &BTreeSet::new()).is_err());
        assert!(publish_worker_siblings(
            &directory.path().join("absent"),
            &BTreeSet::from([directory.path().join("deps")])
        )
        .is_err());
        assert!(confirm_staged_worker(&directory.path().join("absent")).is_err());
        let empty = directory.path().join("empty");
        fs::write(&empty, []).unwrap();
        assert!(confirm_staged_worker(&empty).is_err());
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
