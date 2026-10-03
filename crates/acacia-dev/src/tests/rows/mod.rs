use std::collections::BTreeSet;

use super::*;
use crate::{
    cargo_hack::matrix::{Check, Target},
    import_artifacts::IMPORT_FIXTURE_WORKER,
};

fn placement(tiers: &[&'static str], after: &[&'static str]) -> StepPlacement {
    StepPlacement {
        tiers: tiers.to_vec(),
        after: after.to_vec(),
    }
}

fn workspace_rows() -> (Vec<Row>, Vec<Row>) {
    let root = crate::workspace_root().unwrap();
    let inventory = CargoInventory::workspace(&root).unwrap();
    (
        breadth_rows(&root, &inventory).unwrap(),
        feature_coverage_rows(&inventory).unwrap(),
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
        host: Some(Host::MacOsAarch64),
        env: vec![("CARGO_BUILD_JOBS", "4"), ("ACACIA_REQUIRE_GPU", "1")],
        workspace_env: vec![("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER)],
        executables: vec![IMPORT_FIXTURE_WORKER],
        after: Vec::new(),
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
        r#""command":["cargo","test","-p","acacia-alpha"],"timeout":600,"tiers":["mac","all"],"#,
        r#""env":{"ACACIA_IMPORT_FIXTURE_WORKER_PATH":<worker>,"ACACIA_REQUIRE_GPU":"1","#,
        r#""CARGO_BUILD_JOBS":"4"},"unset":["CARGO_BUILD_TARGET"],"host":["macos-aarch64"],"#,
        r#""probe":["gpu-adapter-hardware"],"kind":"libtest","optional":false,"#,
        r#""after":["import.fixture-worker"]}"#,
    )
    .replace(
        "<worker>",
        &serde_json::to_string(worker.to_str().unwrap()).unwrap(),
    );
    let line = json_line(
        root.path(),
        &row,
        &placement(&["mac", "all"], &["import.fixture-worker"]),
    )
    .unwrap();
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
    );
    let line = json_line(root.path(), &row, &placement(&["all"], &[])).unwrap();
    assert_eq!(
        line,
        concat!(
            r#"{"id":"feature-coverage.acacia-fs.x86_64-unknown-linux-gnu.each","#,
            r#""name":"acacia-fs x86_64-unknown-linux-gnu each feature coverage","#,
            r#""command":["cargo","run","-p","acacia-dev","--","feature-check","cargo","hack","#,
            r#""check","--no-dev-deps","-p","acacia-fs","--lib","--target","#,
            r#""x86_64-unknown-linux-gnu","--each-feature"],"timeout":1200,"tiers":["all"],"#,
            r#""env":{"CARGO_BUILD_JOBS":"2"},"unset":[],"host":["linux-x86_64"],"probe":[],"#,
            r#""kind":null,"optional":false,"after":[]}"#,
        )
    );
}

#[test]
fn the_native_script_probe_row_prints_no_runner_kind() {
    let root = crate::workspace_root().unwrap();
    let (breadth, _) = workspace_rows();
    let row = breadth
        .iter()
        .find(|row| row.id == "breadth.acacia-acceptance-native-script-probe")
        .unwrap();
    let line = json_line(&root, row, &placement(&["all"], &[])).unwrap();
    let line: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(line["kind"], serde_json::Value::Null);
    assert_eq!(line["unset"], serde_json::json!(["CARGO_BUILD_TARGET"]));
}

#[test]
fn generated_rows_have_unique_ids_and_run_cargo() {
    let (breadth, features) = workspace_rows();
    let mut ids = BTreeSet::new();
    for row in breadth.iter().chain(&features) {
        assert!(ids.insert(row.id), "duplicate row `{}`", row.id);
        let command = row.command();
        assert_eq!(command[0], "cargo", "{}", row.id);
        assert!(command.ends_with(&row.args), "{}", row.id);
    }
}

#[test]
fn generated_rows_keep_their_tiers_and_waits() {
    let (breadth, features) = workspace_rows();
    let placements = step_placements();
    let nativeaot = breadth
        .iter()
        .find(|row| row.id == "breadth.acacia-build.nativeaot")
        .unwrap();
    assert_eq!(nativeaot.after, [BUILD_IMPORT_WORKER_FIXTURE]);
    let placement = &placements[nativeaot.id];
    assert_eq!(placement.tiers, ["mac", "all"]);
    // Its tiers also order it behind other .NET steps, which share an output
    // tree rather than produce anything it reads.
    assert_eq!(
        placement.after,
        ["import.fixture-worker", BUILD_IMPORT_WORKER_FIXTURE]
    );
    assert_eq!(placements[features[0].id].tiers, ["all"]);
}

#[test]
fn rows_reject_unknown_families() {
    for args in [Vec::new(), vec!["acceptance".to_owned()]] {
        assert_eq!(rows(args).unwrap_err(), USAGE);
    }
}
