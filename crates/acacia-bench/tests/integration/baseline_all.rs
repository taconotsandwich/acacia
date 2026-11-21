use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn invoke(root: &Path, home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_acacia-bench"))
        .current_dir(root)
        .env("ACACIA_BENCH_HOME", home)
        .args(args)
        .output()
        .unwrap()
}
fn expected(output: &Output, code: i32) {
    assert_eq!(
        output.status.code(),
        Some(code),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn all_baselines_available_samples_and_enforces_noisy_timing_limits() {
    let workspace = tempfile::tempdir().unwrap();
    let storage = tempfile::tempdir().unwrap();
    let root = workspace.path();
    let home = storage.path();
    fs::create_dir(root.join("crates")).unwrap();
    fs::write(root.join("Cargo.toml"), "[workspace]\nmembers=[]\n").unwrap();
    assert!(
        Command::new("git")
            .args(["init", "--quiet"])
            .arg(root)
            .status()
            .unwrap()
            .success()
    );
    fs::write(
        root.join("workload.py"),
        r#"import json
import os
import sys
import time
start=time.perf_counter_ns()
if sys.argv[2] == "nanoseconds":
    time.sleep(0.002)
value=time.perf_counter_ns()-start if sys.argv[2] == "nanoseconds" else 1
with open(os.environ["ACACIA_BENCH_OUTPUT"],"a") as output:
    output.write(json.dumps({"case":sys.argv[1],"metric":sys.argv[2],"value":value})+"\n")
"#,
    )
    .unwrap();
    let registry = r#"schema_version=1
sets=["smoke"]
[capabilities.absent-host]
platforms=["unsupported-host"]
tools={acacia-no-such-tool=["--version"]}
[[targets]]
id="portable"
sets=["smoke"]
runner="command"
source="workload.py"
command=["python3","{output}/workload.py","portable.count","count"]
cases=["portable.count"]
metric="count"
[[targets]]
id="timed"
sets=["smoke"]
runner="command"
source="workload.py"
command=["python3","{output}/workload.py","timed.latency","nanoseconds"]
cases=["timed.latency"]
metric="nanoseconds"
bounds=[{case="timed.latency",metric="nanoseconds",minimum=1}]
[[targets]]
id="absent"
sets=["smoke"]
runner="command"
source="workload.py"
command=["python3","{output}/workload.py","absent.work","count"]
cases=["absent.work"]
metric="count"
capabilities=["absent-host"]
"#;
    fs::write(root.join("benchmarks.toml"), registry).unwrap();
    expected(&invoke(root, home, &["check"]), 0);
    expected(&invoke(root, home, &["build", "all"]), 0);
    let run = invoke(root, home, &["run", "all", "--repeat=1"]);
    expected(&run, 3);
    assert!(String::from_utf8_lossy(&run.stdout).contains("MEASURE timed"));
    expected(
        &invoke(
            root,
            home,
            &[
                "compare",
                "all",
                "--baseline",
                "round-three",
                "--set-baseline",
                "--reason",
                "Verify partial all baselines on a busy host",
            ],
        ),
        0,
    );
    let path = home.join("baselines/all/round-three.json");
    let baseline: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(baseline["run"]["samples"].as_array().unwrap().len(), 1);
    assert_eq!(baseline["run"]["samples"][0]["id"], "portable.count");
    assert_eq!(baseline["run"]["absent"].as_object().unwrap().len(), 2);
    let compared = invoke(root, home, &["compare", "all", "--baseline", "round-three"]);
    expected(&compared, 3);
    let text = String::from_utf8_lossy(&compared.stdout);
    assert!(text.contains("PASS portable.count"), "{text}");
    assert!(text.contains("no baseline yet for timed.latency"), "{text}");
    let original = fs::read(&path).unwrap();
    fs::write(
        root.join("benchmarks.toml"),
        registry.replace("minimum=1", "maximum=0"),
    )
    .unwrap();
    let failed = invoke(root, home, &["run", "all", "--repeat=1"]);
    expected(&failed, 1);
    assert!(String::from_utf8_lossy(&failed.stdout).contains("LIMIT timed.latency"));
    assert_eq!(fs::read(path).unwrap(), original);
}
