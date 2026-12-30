use super::baseline_all::{expected, workspace};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

const REGISTRY: &str = r#"sets=["perf"]
[[targets]]
id="scene-perf"
sets=["perf"]
runner="project-test"
project="game-project"
test_tag="perf"
test_ids=["perf::steady_state"]
cases=["combat.steady-state"]
metric="bytes"
"#;

fn write_project(root: &Path, stamp: &str) {
    let dir = root.join("game-project");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("game.acaprj"), format!("name = \"game\"\n# {stamp}\n")).unwrap();
}

fn write_fake_acacia(path: &Path, alloc_bytes: u64, passed: bool) {
    let status = if passed { "passed" } else { "failed" };
    let exit_code = if passed { 0 } else { 1 };
    let failures = if passed {
        "[]".to_owned()
    } else {
        r#"[{"message": "allocated bytes budget exceeded: measured 900 bytes/frame > limit 512 over 60 frames"}]"#
            .to_owned()
    };
    let script = format!(
        r#"#!/usr/bin/env python3
import json
import os
import sys

args = sys.argv[1:]
assert args[:2] == ["test", "run"], args
assert "--project" in args, args
assert "--suite" in args and args[args.index("--suite") + 1] == "engine", args
assert "--format" in args and args[args.index("--format") + 1] == "json", args
assert "--tag" in args and args[args.index("--tag") + 1] == "perf", args
assert "--id" in args and args[args.index("--id") + 1] == "perf::steady_state", args

artifact_root = os.path.join(os.getcwd(), "artifacts")
os.makedirs(artifact_root, exist_ok=True)
report = {{
    "artifact_root": artifact_root,
    "results": [{{
        "descriptor": {{"id": "perf::steady_state"}},
        "status": "{status}",
        "failures": {failures},
        "measurements": [{{
            "name": "combat.steady-state",
            "sample_frames": 60,
            "median_frame_ms": 2.0,
            "p95_frame_ms": 3.0,
            "allocations_per_frame": 1,
            "allocated_bytes_per_frame": {alloc_bytes},
            "managed_allocated_bytes_per_frame": 128,
            "peak_rss_bytes": 1048576
        }}]
    }}]
}}
with open(os.path.join(artifact_root, "results.json"), "w") as handle:
    json.dump(report, handle)
print(json.dumps({{"artifact_root": artifact_root, "results": []}}))
sys.exit({exit_code})
"#
    );
    acacia_process_supervisor::write_executable(path, script.as_bytes()).unwrap();
}

fn invoke_with_bin(root: &Path, home: &Path, bin: &Path, args: &[&str]) -> Output {
    let mut command: Command = super::command_help::benchmark_command();
    command
        .current_dir(root)
        .env("ACACIA_BENCH_HOME", home)
        .env("ACACIA_BENCH_PROJECT_TEST_BIN", bin)
        .args(args);
    command.output().unwrap()
}

#[test]
fn project_test_runner_checks_records_and_gates_exact_measurements() {
    let workspace = workspace();
    let storage = tempfile::tempdir().unwrap();
    let tools = tempfile::tempdir().unwrap();
    let (root, home) = (workspace.path(), storage.path());
    fs::write(
        root.join("benchmarks.toml"),
        crate::test_support::registry_text(REGISTRY).unwrap(),
    )
    .unwrap();
    write_project(root, "v1");
    let fake_acacia = tools.path().join("fake-acacia");
    write_fake_acacia(&fake_acacia, 256, true);

    expected(&invoke_with_bin(root, home, &fake_acacia, &["check"]), 0);

    let record = ["record", "scene-perf", "--repeat=1", "--baseline=main", "--reason=init"];
    let recorded = invoke_with_bin(root, home, &fake_acacia, &record);
    expected(&recorded, 0);
    let stdout = String::from_utf8_lossy(&recorded.stdout);
    assert!(
        stdout.contains("combat.steady-state.allocated_bytes_per_frame"),
        "{stdout}"
    );
    assert!(
        stdout.contains("combat.steady-state.managed_allocated_bytes_per_frame"),
        "{stdout}"
    );
    assert!(stdout.contains("combat.steady-state.peak_rss_bytes"), "{stdout}");

    let gate = ["gate", "scene-perf", "--repeat=1", "--baseline=main"];
    let unchanged = invoke_with_bin(root, home, &fake_acacia, &gate);
    expected(&unchanged, 0);
    let stdout = String::from_utf8_lossy(&unchanged.stdout);
    assert!(
        stdout.contains("PASS combat.steady-state.allocated_bytes_per_frame (bytes) baseline=256 current=256"),
        "{stdout}"
    );

    write_project(root, "v2-regressed");
    write_fake_acacia(&fake_acacia, 512, true);
    let regressed = invoke_with_bin(root, home, &fake_acacia, &gate);
    expected(&regressed, 1);
    let stdout = String::from_utf8_lossy(&regressed.stdout);
    assert!(
        stdout.contains("REGRESSION combat.steady-state.allocated_bytes_per_frame (bytes) baseline=256 current=512"),
        "{stdout}"
    );

    write_project(root, "v3-budget-failed");
    write_fake_acacia(&fake_acacia, 900, false);
    let failed = invoke_with_bin(root, home, &fake_acacia, &gate);
    expected(&failed, 1);
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&failed.stdout),
        String::from_utf8_lossy(&failed.stderr)
    );
    assert!(
        combined.contains("project test 'perf::steady_state' failed: allocated bytes budget exceeded"),
        "{combined}"
    );
    assert!(!combined.contains("artifact_root"), "{combined}");
}
