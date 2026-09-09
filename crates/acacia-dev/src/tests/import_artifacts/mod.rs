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
            "-p",
            "acacia-play-child",
            "--test",
            "input_injection",
            "--test",
            "project_play",
            "--test",
            "runtime_api_probe",
            "--test",
            "scripted_play",
            "--no-run",
            "--message-format=json-render-diagnostics",
        ]
    );

    let Some(args) = pinned_command_arguments(locate_build_libtest_hosts(Path::new("/workspace")))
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
        require_staged_source("build-import-fixture", &[IMPORT_FIXTURE_WORKER.to_owned()]).is_ok()
    );
}

#[test]
fn every_staged_host_is_a_libtest_host_of_the_coreclr_tiers() {
    let mut hosts = BTreeSet::new();
    for step in coreclr_steps().into_iter().chain(dogfood_runtime_steps()) {
        if !["acacia-editor-runtime", "acacia-play-child"]
            .iter()
            .any(|package| step.args.starts_with(&["test", "-p", package]))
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
