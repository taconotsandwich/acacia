use std::collections::BTreeSet;

use super::*;
use crate::cargo_hack::matrix::{Check, Package, Target, package_checks};
use acacia_dev_fixtures::import_artifacts::IMPORT_FIXTURE_WORKER;

mod feature_coverage;
mod ui_breadth;

fn workspace_rows() -> (Vec<Row>, Vec<Row>) {
    let root = acacia_dev_support::workspace_root().unwrap();
    let inventory = CargoInventory::workspace(&root).unwrap();
    (
        breadth_rows(&root, &inventory).unwrap(),
        feature_coverage_rows(&inventory, None).unwrap(),
    )
}

#[test]
fn libtest_rows_print_the_runner_keys_in_order() {
    let root = tempfile::tempdir().unwrap();
    let row = Row {
        id: "breadth.acacia-alpha",
        name: "acacia-alpha breadth tests",
        args: vec!["test", "-p", "acacia-alpha"],
        timeout: 600,
        host: Host::MacOsAarch64,
        tiers: &["macos"],
        env: vec![("ACACIA_REQUIRE_GPU", "1")],
        workspace_env: vec![("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER)],
        waits: &["import.fixture-worker"],
        kind: RowKind::Libtest(Libtest {
            package_wide: true,
            suites: vec![Suite {
                package: "acacia-alpha",
                target: CargoTestTarget::Lib,
                lib_runner: None,
            }],
            capability: Capability::GpuAdapter,
        }),
    };
    let worker = root.path().join(IMPORT_FIXTURE_WORKER);
    let expected = concat!(
        r#"{"id":"breadth.acacia-alpha","name":"acacia-alpha breadth tests","#,
        r#""command":["cargo","test","-p","acacia-alpha","--locked","--no-fail-fast"],"timeout":600,"#,
        r#""tiers":["macos"],"#,
        r#""env":{"ACACIA_IMPORT_FIXTURE_WORKER_PATH":<worker>,"ACACIA_REQUIRE_GPU":"1"},"#,
        r#""unset":[],"host":["macos-aarch64"],"#,
        r#""probe":["gpu-adapter-hardware"],"needs":[],"resource":["gpu"],"kind":"libtest","#,
        r#""optional":false,"#,
        r#""after":["import.fixture-worker"]}"#,
    )
    .replace("<worker>", &serde_json::to_string(worker.to_str().unwrap()).unwrap());
    let line = json_line(root.path(), &row).unwrap();
    assert_eq!(line, expected);
}

#[test]
fn feature_rows_print_the_snapshot_command_without_a_runner_kind() {
    let root = tempfile::tempdir().unwrap();
    let row = feature_row(
        "acacia-fs",
        Check {
            target: Target::Linux,
            args: [
                "hack",
                "check",
                "--no-dev-deps",
                "-p",
                "acacia-fs",
                "--lib",
                "--target",
                "x86_64-unknown-linux-gnu",
                "--each-feature",
            ]
            .map(str::to_owned)
            .to_vec(),
            mode: "each",
        },
        1,
    );
    let line = json_line(root.path(), &row).unwrap();
    assert_eq!(
        line,
        concat!(
            r#"{"id":"feature-coverage.acacia-fs.x86_64-unknown-linux-gnu.each","#,
            r#""name":"acacia-fs x86_64-unknown-linux-gnu each feature coverage","#,
            r#""command":["cargo","run","-p","acacia-dev-check","--locked","--","feature-check","cargo","hack","#,
            r#""check","--no-dev-deps","-p","acacia-fs","--lib","--target","#,
            r#""x86_64-unknown-linux-gnu","--each-feature"],"timeout":1200,"tiers":["linux"],"#,
            r#""env":{},"unset":[],"host":["linux-x86_64"],"probe":[],"needs":[],"#,
            r#""resource":["feature-coverage"],"kind":null,"optional":false,"after":[]}"#,
        )
    );
}

#[test]
fn cold_windows_rows_get_a_longer_limit() {
    let timeout = |package: &str, target: Target| {
        feature_row(
            package,
            Check {
                target,
                args: Vec::new(),
                mode: "each",
            },
            1,
        )
        .timeout
    };
    assert_eq!(timeout("acacia-audio", Target::Windows), 2_400);
    assert_eq!(timeout("acacia-script-cs", Target::Windows), 2_400);
    assert_eq!(timeout("acacia-audio", Target::Linux), 1_200);
}

#[test]
fn editor_packages_have_only_the_two_supported_native_host_checks() {
    let features = std::collections::BTreeMap::new();
    let package = Package {
        name: "acacia-editor",
        features: &features,
        library: true,
    };
    let hosts = package_checks(&package)
        .unwrap()
        .into_iter()
        .filter(|check| check.mode == "each")
        .map(|check| feature_row(package.name, check, 1).host)
        .collect::<Vec<_>>();
    assert_eq!(hosts, [Host::LinuxX86_64, Host::MacOsAarch64]);
}

#[test]
fn a_row_without_tests_prints_no_runner_kind() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let (breadth, _) = workspace_rows();
    let row = breadth
        .iter()
        .find(|row| row.id == "breadth.acacia-package-editor-fixture")
        .unwrap();
    let line = json_line(&root, row).unwrap();
    let line: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(line["kind"], serde_json::Value::Null);
    assert_eq!(line["unset"], serde_json::json!([]));
}

#[test]
fn generated_rows_have_unique_ids_and_run_cargo() {
    let (breadth, features) = workspace_rows();
    let mut ids = BTreeSet::new();
    for row in breadth.iter().chain(&features) {
        assert!(ids.insert(row.id), "duplicate row `{}`", row.id);
        let command = row.command();
        assert_eq!(command[0], "cargo", "{}", row.id);
        let written = |word: &&str| !matches!(*word, "--locked" | "--no-fail-fast");
        let arguments = row.args.iter().copied().filter(written).collect::<Vec<_>>();
        let given = command.iter().copied().filter(written).collect::<Vec<_>>();
        assert!(given.ends_with(&arguments), "{}", row.id);
        let options = command.split(|word| *word == "--").next().unwrap();
        assert!(options.contains(&"--locked"), "{}", row.id);
        if matches!(row.kind, RowKind::Libtest(_)) {
            assert!(options.contains(&"--no-fail-fast"), "{}", row.id);
        }
    }
}

#[test]
fn generated_rows_keep_their_waits() {
    let (breadth, features) = workspace_rows();
    // Each acacia-build row waits for the producer of the worker its tests
    // run, then for the step that stages that worker beside its libtest hosts.
    for id in [
        "breadth.acacia-build",
        "breadth.acacia-build.nativeaot",
        "breadth.acacia-build.tileset3d",
    ] {
        let row = breadth.iter().find(|row| row.id == id).unwrap();
        assert_eq!(
            row.waits,
            ["import.fixture-worker", BUILD_IMPORT_WORKER_FIXTURE],
            "{id}"
        );
    }
    assert!(features[0].waits.is_empty());
}

#[test]
fn waits_do_not_inherit_their_producers_dotnet_need() {
    let row = Row {
        id: "breadth.acacia-alpha",
        name: "acacia-alpha breadth tests",
        args: vec!["test", "-p", "acacia-alpha"],
        timeout: 600,
        host: Host::MacOsAarch64,
        tiers: &["macos"],
        env: Vec::new(),
        workspace_env: Vec::new(),
        waits: &["editor.managed-declarations"],
        kind: RowKind::Libtest(Libtest {
            package_wide: true,
            suites: vec![Suite {
                package: "acacia-alpha",
                target: CargoTestTarget::Lib,
                lib_runner: None,
            }],
            capability: Capability::GpuAdapter,
        }),
    };

    assert!(!row.needs().contains(&"dotnet"));
}

/// A row of acacia-cli's tests in `target`, of the whole package or not.
fn acacia_cli_row(package_wide: bool, target: CargoTestTarget) -> Row {
    Row {
        id: "breadth.acacia-cli.alpha",
        name: "acacia-cli alpha breadth tests",
        args: vec!["test", "-p", "acacia-cli"],
        timeout: 600,
        host: Host::LinuxX86_64,
        tiers: &["dev-only-host"],
        env: Vec::new(),
        workspace_env: Vec::new(),
        waits: &[],
        kind: RowKind::Libtest(Libtest {
            package_wide,
            suites: vec![Suite {
                package: "acacia-cli",
                target,
                lib_runner: None,
            }],
            capability: Capability::None,
        }),
    }
}

#[test]
fn a_row_holds_the_bin_lane_of_a_package_whose_bins_its_tests_can_build() {
    assert_eq!(
        acacia_cli_row(false, CargoTestTarget::IntegrationTest("integration")).resources(),
        ["acacia-cli-bin"]
    );
    assert_eq!(
        acacia_cli_row(false, CargoTestTarget::Bin("acacia")).resources(),
        ["acacia-cli-bin"]
    );
    assert_eq!(
        acacia_cli_row(true, CargoTestTarget::Lib).resources(),
        ["acacia-cli-bin"],
        "a package-wide run builds every target"
    );
    assert_eq!(
        acacia_cli_row(false, CargoTestTarget::Lib).resources(),
        Vec::<&str>::new(),
        "testing the lib alone builds no bin"
    );
}

#[test]
fn the_cli_import_row_needs_dotnet_and_no_bin_lane() {
    let (breadth, _) = workspace_rows();
    let row = breadth
        .iter()
        .find(|row| row.id == "breadth.acacia-cli.import")
        .expect("breadth.acacia-cli.import row");
    assert_eq!(row.waits, ["import.fixture-worker"]);
    assert!(row.needs().contains(&"dotnet"));
    assert_eq!(row.resources(), ["dotnet-output"]);
    assert!(
        row.workspace_env
            .contains(&("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER))
    );
}

#[test]
fn non_managed_breadth_rows_do_not_declare_dotnet() {
    let (breadth, _) = workspace_rows();
    for id in ["breadth.acacia-project", "breadth.acacia-editor-app.lib"] {
        let row = breadth.iter().find(|row| row.id == id).unwrap();
        assert!(!row.needs().contains(&"dotnet"), "{id}");
    }
}

#[test]
fn acacia_import_default_and_shader_compiler_rows_coexist_with_expected_wiring() {
    let (breadth, _) = workspace_rows();
    let default_row = breadth
        .iter()
        .find(|row| row.id == "breadth.acacia-import")
        .expect("default breadth.acacia-import row");
    assert_eq!(default_row.waits, ["import.fixture-worker"]);
    assert!(default_row.needs().contains(&"dotnet"));
    assert_eq!(default_row.resources(), ["acacia-cli-bin", "acacia-import-worker-bin"]);

    let compiler_row = breadth
        .iter()
        .find(|row| row.id == "breadth.acacia-import.shader-compiler")
        .expect("breadth.acacia-import.shader-compiler row");
    assert_eq!(compiler_row.timeout, 1200);
    assert_eq!(compiler_row.waits, ["import.fixture-worker"]);
    assert!(compiler_row.needs().contains(&"dotnet"));
    assert!(compiler_row.resources().is_empty());
    assert!(
        compiler_row
            .workspace_env
            .contains(&("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER))
    );
    let RowKind::Libtest(libtest) = &compiler_row.kind else {
        panic!("breadth.acacia-import.shader-compiler must be a libtest row");
    };
    assert_eq!(libtest.suites.len(), 1);
    assert_eq!(libtest.suites[0].target, CargoTestTarget::Lib);
}

#[test]
fn rows_reject_unknown_families() {
    for args in [Vec::new(), vec!["acceptance".to_owned()]] {
        let error = rows(args).unwrap_err();
        assert!(matches!(error, RowsError::Usage), "{error}");
        assert_eq!(error.to_string(), USAGE);
    }
}

#[test]
fn json_line_for_profile_rewrites_breadth_rows_and_leaves_feature_coverage_alone() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let inventory = CargoInventory::workspace(&root).unwrap();
    let two_d = acacia_engine_packages::resolve_bundled_editor_build_profile("2d")
        .unwrap()
        .packages;
    let (breadth, features) = workspace_rows();

    let play_row = breadth
        .iter()
        .find(|row| row.id == "breadth.acacia-play-child")
        .unwrap();
    let play_json: serde_json::Value =
        serde_json::from_str(&json_line_for_profile(&root, play_row, Some((&inventory, &two_d))).unwrap()).unwrap();
    let play_cmd = play_json["command"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect::<Vec<_>>();
    assert!(play_cmd.contains(&"--no-default-features"), "{play_cmd:?}");
    assert!(play_json.get("profile_reason").is_none(), "{play_json}");

    let viewport_row = breadth
        .iter()
        .find(|row| row.id == "breadth.acacia-editor-app.viewport")
        .unwrap();
    let viewport_json: serde_json::Value =
        serde_json::from_str(&json_line_for_profile(&root, viewport_row, Some((&inventory, &two_d))).unwrap()).unwrap();
    assert_eq!(viewport_json["profile_reason"], "outside profile");

    let feat = features.first().unwrap();
    let plain = json_line(&root, feat).unwrap();
    let scoped = json_line_for_profile(&root, feat, Some((&inventory, &two_d))).unwrap();
    assert_eq!(plain, scoped);
}
