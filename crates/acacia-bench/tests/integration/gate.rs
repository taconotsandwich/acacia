use super::baseline_all::{expected, invoke, workspace};
use std::{fs, path::Path};

const REGISTRY: &str = r#"sets=["smoke"]
[[targets]]
id="counter"
sets=["smoke"]
runner="command"
source="workload.py"
command=["python3","{output}/workload.py","counter.work","count"]
cases=["counter.work"]
metric="count"
[[targets]]
id="timed"
sets=["smoke"]
runner="command"
source="workload.py"
command=["python3","{output}/workload.py","timed.latency","nanoseconds"]
cases=["timed.latency"]
metric="nanoseconds"
"#;

fn write_workload(root: &Path, value: u32) {
    let source = format!(
        r#"import json, os, sys
with open(os.environ["ACACIA_BENCH_OUTPUT"], "a") as output:
    output.write(json.dumps({{"case": sys.argv[1], "metric": sys.argv[2], "value": {value}}}) + "\n")
"#
    );
    fs::write(root.join("workload.py"), source).unwrap();
}

#[test]
fn a_recorded_baseline_gates_later_runs_and_nothing_else_does() {
    let workspace = workspace();
    let storage = tempfile::tempdir().unwrap();
    let (root, home) = (workspace.path(), storage.path());
    fs::write(
        root.join("benchmarks.toml"),
        crate::test_support::registry_text(REGISTRY).unwrap(),
    )
    .unwrap();
    write_workload(root, 100);
    let gate = |target| invoke(root, home, &["gate", target, "--repeat=1", "--baseline=main"]);

    let missing = gate("counter");
    expected(&missing, 77);
    let error = String::from_utf8_lossy(&missing.stderr);
    assert!(error.contains("no baseline main of counter"), "{error}");
    assert!(error.contains("just bench record counter --baseline main"), "{error}");
    let output = String::from_utf8_lossy(&missing.stdout);
    assert!(!output.contains("MEASURE"), "{output}");

    let record = ["record", "smoke", "--repeat=1", "--baseline=main", "--reason=first"];
    expected(&invoke(root, home, &record), 0);
    assert!(home.join("baselines/smoke/main.json").is_file());

    let unchanged = gate("smoke");
    expected(&unchanged, 0);
    let output = String::from_utf8_lossy(&unchanged.stdout);
    assert!(output.contains("MEASURE counter"), "{output}");
    assert!(
        output.contains("PASS counter.work (count) baseline=100 current=100"),
        "{output}"
    );
    assert!(output.contains("GATE judged=1 not judged=1"), "{output}");

    let unjudged = gate("timed");
    expected(&unjudged, 1);
    let error = String::from_utf8_lossy(&unjudged.stderr);
    assert!(error.contains("no sample could be judged"), "{error}");

    write_workload(root, 200);
    let regressed = gate("counter");
    expected(&regressed, 1);
    let output = String::from_utf8_lossy(&regressed.stdout);
    assert!(
        output.contains("REGRESSION counter.work (count) baseline=100 current=200"),
        "{output}"
    );
}
