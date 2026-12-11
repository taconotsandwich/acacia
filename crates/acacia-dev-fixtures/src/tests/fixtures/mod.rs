use std::collections::BTreeSet;

use super::*;

#[test]
fn fixture_rows_build_distinct_executables_into_one_folder() {
    // Fixture steps may run at once in the shared folder. Each replaces only
    // its own executable there, because no two rows build the same name.
    let executables = FIXTURES
        .iter()
        .flat_map(|fixture| fixture.executable.target_names)
        .collect::<BTreeSet<_>>();
    assert_eq!(executables.len(), FIXTURES.len());
    let names = FIXTURES.map(|fixture| fixture.name);
    assert_eq!(names.iter().collect::<BTreeSet<_>>().len(), FIXTURES.len());
    let published = FIXTURES.map(|fixture| fixture.published);
    assert_eq!(published.iter().collect::<BTreeSet<_>>().len(), FIXTURES.len());
    for fixture in FIXTURES {
        assert_eq!(fixture.executable.target_names.len(), 1, "{}", fixture.name);
        assert!(!fixture.args.contains(&"--target-dir"), "{}", fixture.name);
        assert!(
            fixture.build_args().ends_with(&["--target-dir", FIXTURE_TARGET]),
            "{}",
            fixture.name
        );
    }
}

#[test]
fn fixture_command_requires_one_known_row() {
    for args in [vec![], vec!["unknown"], vec!["play-child", "extra"]] {
        let args = args.into_iter().map(str::to_owned).collect();
        let error = stage_fixture(args).unwrap_err();
        assert!(
            error.contains("fixture requires one of <import-worker|play-child|"),
            "{error}"
        );
    }
}

#[test]
fn fixture_profiles_omit_debug_info_and_symbols() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::create_dir(root.join("src")).unwrap();
    std::fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"fixture-probe\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[[bin]]\nname = \"fixture-probe\"\npath = \"src/main.rs\"\n\n[workspace]\n[profile.dev]\ndebug = 1\n[profile.test]\ndebug = 1\n",
    )
    .unwrap();
    std::fs::write(
        root.join("Cargo.lock"),
        "version = 4\n[[package]]\nname = \"fixture-probe\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(
        root.join("src/lib.rs"),
        "#[unsafe(no_mangle)]\n#[inline(never)]\npub fn acacia_fixture_symbol_sentinel() -> u32 { 42 }\n#[test]\nfn worker() { assert_eq!(std::hint::black_box(acacia_fixture_symbol_sentinel)(), 42); }\n",
    )
    .unwrap();
    std::fs::write(
        root.join("src/main.rs"),
        "fn main() { assert_eq!(std::hint::black_box(fixture_probe::acacia_fixture_symbol_sentinel)(), 42); }\n",
    )
    .unwrap();
    std::fs::write(
        root.join("build.rs"),
        "fn main() { assert_eq!(std::env::var(\"DEBUG\").unwrap(), \"false\"); }\n",
    )
    .unwrap();

    let worker = Fixture {
        name: "worker",
        args: &["test", "-p", "fixture-probe", "--lib", "--no-run"],
        scope: ProfileScope::None,
        executable: CargoArtifactSelector {
            label: "fixture test worker",
            target_names: &["fixture_probe"],
            target_kind: "lib",
            test_profile: true,
        },
        published: "",
    };
    let cli = Fixture {
        name: "cli",
        args: &["build", "-p", "fixture-probe", "--bin", "fixture-probe"],
        scope: ProfileScope::None,
        executable: binary("fixture CLI", &["fixture-probe"]),
        published: "",
    };
    for fixture in [&worker, &cli] {
        let executable = fixture.build(root).expect("fixture omits debug info and symbols");
        #[cfg(target_os = "linux")]
        {
            let bytes = std::fs::read(&executable).unwrap();
            let symbol = b"acacia_fixture_symbol_sentinel";
            assert!(
                !bytes.windows(symbol.len()).any(|window| window == symbol),
                "captured fixture retains its static symbol table"
            );
        }
        assert!(Command::new(executable).arg("worker").status().unwrap().success());
    }
}

#[test]
fn scoped_fixtures_build_with_engine_profile_and_acceptance_only_keep_current_build() {
    let two_d = acacia_engine_packages::resolve_bundled_editor_build_profile("2d")
        .unwrap()
        .packages;
    let core = acacia_engine_packages::resolve_bundled_editor_build_profile("core")
        .unwrap()
        .packages;
    let full = acacia_engine_packages::resolve_bundled_editor_build_profile("full")
        .unwrap()
        .packages;

    // Unset and full preserve the baseline args on every fixture.
    for fixture in FIXTURES {
        let base = fixture.build_args().into_iter().map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(fixture.build_args_for_profile(None), base, "{}", fixture.name);
        assert_eq!(fixture.build_args_for_profile(Some(&full)), base, "{}", fixture.name);
    }

    // Acceptance-only fixtures keep their current build under narrow profiles.
    for fixture in [
        &CONTROLLED_PLAY_CHILD,
        &EDITOR_UI_DRIVER,
        &TEST_WORKER,
        &TARGET_DEVICE_RUNNER,
    ] {
        let base = fixture.build_args().into_iter().map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(fixture.build_args_for_profile(Some(&two_d)), base, "{}", fixture.name);
        assert_eq!(fixture.build_args_for_profile(Some(&core)), base, "{}", fixture.name);
    }

    // import-worker scopes acacia-import with Import context + import-worker-fixtures.
    let worker_2d = IMPORT_WORKER.build_args_for_profile(Some(&two_d));
    assert!(worker_2d.contains(&"--no-default-features".to_owned()));
    let worker_feats = &worker_2d[worker_2d.iter().position(|a| a == "--features").unwrap() + 1];
    assert!(worker_feats.split(',').any(|f| f == "acacia-rendering2d"));
    assert!(worker_feats.split(',').any(|f| f == "import-worker-fixtures"));
    assert!(!worker_feats.split(',').any(|f| f == "acacia-rendering3d"));
    assert!(worker_2d.ends_with(&[
        "--locked".to_owned(),
        "--target-dir".to_owned(),
        FIXTURE_TARGET.to_owned()
    ]));

    // play-child scopes acacia-play-child with PlayChild context + test-support.
    let child_2d = PLAY_CHILD.build_args_for_profile(Some(&two_d));
    assert!(child_2d.contains(&"--no-default-features".to_owned()));
    let child_feats = &child_2d[child_2d.iter().position(|a| a == "--features").unwrap() + 1];
    assert!(child_feats.split(',').any(|f| f == "play-backend"));
    assert!(child_feats.split(',').any(|f| f == "editor-package-acacia-editor"));
    assert!(child_feats.split(',').any(|f| f == "test-support"));
    assert!(!child_feats.split(',').any(|f| f == "editor-package-acacia-rendering3d"));

    // acacia-cli replaces `full` with the scoped Cli list + import + conditional editor + dotnet-sdk-acceptance.
    let cli_2d = ACACIA_CLI.build_args_for_profile(Some(&two_d));
    assert!(cli_2d.contains(&"--no-default-features".to_owned()));
    let cli_2d_feats = &cli_2d[cli_2d.iter().position(|a| a == "--features").unwrap() + 1];
    assert!(!cli_2d_feats.split(',').any(|f| f == "full"));
    assert!(!cli_2d_feats.split(',').any(|f| f == "lighting"));
    assert!(cli_2d_feats.split(',').any(|f| f == "build"));
    assert!(cli_2d_feats.split(',').any(|f| f == "import"));
    assert!(cli_2d_feats.split(',').any(|f| f == "editor"));
    assert!(
        cli_2d_feats
            .split(',')
            .any(|f| f == "acacia-editor-cli/import-worker-fixtures")
    );
    assert!(cli_2d_feats.split(',').any(|f| f == "dotnet-sdk-acceptance"));

    let cli_core = ACACIA_CLI.build_args_for_profile(Some(&core));
    let cli_core_feats = &cli_core[cli_core.iter().position(|a| a == "--features").unwrap() + 1];
    assert!(!cli_core_feats.split(',').any(|f| f == "editor"));
    assert!(
        !cli_core_feats
            .split(',')
            .any(|f| f == "acacia-editor-cli/import-worker-fixtures")
    );
    assert!(cli_core_feats.split(',').any(|f| f == "import"));
    assert!(cli_core_feats.split(',').any(|f| f == "dotnet-sdk-acceptance"));
}

#[test]
fn parse_engine_profile_validates_ids_and_detects_full() {
    let core = parse_engine_profile("acacia-core").unwrap();
    assert_eq!(core.enabled(), ["acacia-core"]);
    assert!(!is_full_profile(&core));

    let phys = parse_engine_profile("acacia-physics2d").unwrap();
    assert_eq!(phys.enabled(), ["acacia-core", "acacia-physics", "acacia-physics2d"]);

    let full = acacia_engine_packages::resolve_bundled_editor_build_profile("full")
        .unwrap()
        .packages;
    let roundtrip = parse_engine_profile(&full.enabled().join(",")).unwrap();
    assert!(is_full_profile(&roundtrip));

    for invalid in ["", "acacia-core,", "nope", "acacia-core,acacia-core"] {
        assert!(parse_engine_profile(invalid).is_err(), "{invalid:?}");
    }
}
