use super::*;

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

fn command_environment(command: &Command) -> Vec<(String, Option<String>)> {
    command
        .get_envs()
        .map(|(key, value)| {
            (
                key.to_string_lossy().into_owned(),
                value.map(|value| value.to_string_lossy().into_owned()),
            )
        })
        .collect()
}

fn host_command_arguments(command: &Command) -> Vec<String> {
    assert_eq!(command_environment(command), [("CARGO_BUILD_TARGET".to_owned(), None)]);
    assert_eq!(command.get_current_dir(), Some(Path::new("/workspace")));
    command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
}

#[test]
fn the_locate_command_builds_the_libtest_hosts_for_the_host() {
    let commands = CORECLR_LIBTEST_HOSTS
        .iter()
        .map(|&(package, hosts)| {
            host_command_arguments(&locate_coreclr_libtest_hosts(
                Path::new("/workspace"),
                &BTreeMap::new(),
                package,
                hosts,
            ))
        })
        .collect::<Vec<_>>();
    assert_eq!(
        commands,
        [
            vec![
                "test",
                "-p",
                "acacia-editor-runtime",
                "--test",
                "scripted_play",
                "--no-run",
                "--message-format=json-render-diagnostics",
            ],
            vec![
                "test",
                "-p",
                "acacia-play-child",
                "--test",
                "integration",
                "--no-run",
                "--message-format=json-render-diagnostics",
            ],
        ]
    );

    assert_eq!(
        host_command_arguments(&locate_build_libtest_hosts(Path::new("/workspace"), &BTreeMap::new())),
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
fn the_locate_command_builds_the_hosts_under_the_chosen_steps_variables() {
    let step_env = parse_step_environment(
        r#"{"CARGO_TARGET_DIR":"/workspace/target/coverage","CARGO_BUILD_TARGET":"wasm32-unknown-unknown"}"#,
    )
    .unwrap();
    let expected = [
        ("CARGO_BUILD_TARGET".to_owned(), None),
        (
            "CARGO_TARGET_DIR".to_owned(),
            Some("/workspace/target/coverage".to_owned()),
        ),
    ];
    assert_eq!(
        command_environment(&locate_build_libtest_hosts(Path::new("/workspace"), &step_env)),
        expected
    );
    for &(package, hosts) in CORECLR_LIBTEST_HOSTS {
        assert_eq!(
            command_environment(&locate_coreclr_libtest_hosts(
                Path::new("/workspace"),
                &step_env,
                package,
                hosts,
            )),
            expected
        );
    }
}

#[test]
fn the_chosen_steps_variables_are_one_json_object_of_strings() {
    for json in ["", "[]", r#"{"CARGO_TARGET_DIR":1}"#] {
        let error = parse_step_environment(json).unwrap_err();
        assert!(
            error.starts_with("ACACIA_CHECK_STEP_ENV is not a JSON object of strings: "),
            "{error}"
        );
    }
}

#[test]
fn the_worker_is_published_beside_every_libtest_host() {
    let directory = tempfile::tempdir().unwrap();
    let source = staged_source(directory.path());
    let hosts = BTreeSet::from([directory.path().join("deps"), directory.path().join("other")]);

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
    assert!(
        publish_worker_siblings(
            CORECLR_FIXTURE_LABEL,
            &directory.path().join("absent"),
            &BTreeSet::from([directory.path().join("deps")])
        )
        .is_err()
    );
    assert!(confirm_staged_worker(CORECLR_FIXTURE_LABEL, &directory.path().join("absent")).is_err());
    let empty = directory.path().join("empty");
    fs::write(&empty, []).unwrap();
    assert!(confirm_staged_worker(CORECLR_FIXTURE_LABEL, &empty).is_err());
}

#[test]
fn coreclr_fixture_command_requires_its_exact_source() {
    assert!(provision_coreclr_import_fixture(Vec::new()).is_err());
    assert!(provision_coreclr_import_fixture(vec!["unexpected".to_owned()]).is_err());
    assert!(
        provision_coreclr_import_fixture(vec![
            IMPORT_FIXTURE_WORKER.to_owned(),
            "target/guessed/deps/acacia-import-worker".to_owned(),
        ])
        .is_err()
    );
}

#[test]
fn build_fixture_command_requires_its_exact_source() {
    let rejected = provision_build_import_fixture(Vec::new()).unwrap_err();
    assert!(rejected.contains("build-import-fixture"), "{rejected}");
    assert!(provision_build_import_fixture(vec!["unexpected".to_owned()]).is_err());
    assert!(
        provision_build_import_fixture(vec![
            IMPORT_FIXTURE_WORKER.to_owned(),
            "target/guessed/deps/acacia-import-worker".to_owned(),
        ])
        .is_err()
    );
    assert!(require_staged_source("build-import-fixture", &[IMPORT_FIXTURE_WORKER.to_owned()]).is_ok());
}

#[test]
fn coreclr_locate_command_scopes_play_child_under_narrow_engine_profile() {
    let two_d = acacia_engine_packages::resolve_bundled_editor_build_profile("2d")
        .unwrap()
        .packages;
    let full = acacia_engine_packages::resolve_bundled_editor_build_profile("full")
        .unwrap()
        .packages;

    let play_2d = host_command_arguments(&locate_coreclr_libtest_hosts_for_profile(
        Path::new("/workspace"),
        &BTreeMap::new(),
        "acacia-play-child",
        &["integration"],
        Some(&two_d),
    ));
    assert!(play_2d.contains(&"--no-default-features".to_owned()));
    let feats = &play_2d[play_2d.iter().position(|a| a == "--features").unwrap() + 1];
    assert!(feats.split(',').any(|f| f == "play-backend"));
    assert!(feats.split(',').any(|f| f == "editor-package-acacia-editor"));
    assert!(!feats.split(',').any(|f| f == "editor-package-acacia-rendering3d"));

    let runtime_2d = host_command_arguments(&locate_coreclr_libtest_hosts_for_profile(
        Path::new("/workspace"),
        &BTreeMap::new(),
        "acacia-editor-runtime",
        &["scripted_play"],
        Some(&two_d),
    ));
    assert!(!runtime_2d.contains(&"--no-default-features".to_owned()));

    let play_full = host_command_arguments(&locate_coreclr_libtest_hosts_for_profile(
        Path::new("/workspace"),
        &BTreeMap::new(),
        "acacia-play-child",
        &["integration"],
        Some(&full),
    ));
    assert!(!play_full.contains(&"--no-default-features".to_owned()));
}
