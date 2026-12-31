use super::baseline_all::{expected, workspace};
use std::{
    env, fs,
    path::{Path, PathBuf},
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
cases=["perf.steady_state.combat.steady-state"]
metric="bytes"
"#;

const FAKE_ACACIA_SRC: &str = r##"use std::{env, fs, path::PathBuf, process};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    assert!(args.len() >= 2 && args[0] == "test" && args[1] == "run", "{args:?}");
    let flag_value = |flag: &str| {
        args.iter()
            .position(|arg| arg == flag)
            .and_then(|idx| args.get(idx + 1))
            .map(String::as_str)
    };
    let project_path = PathBuf::from(flag_value("--project").expect("project flag"));
    assert!(!project_path.join("builds").exists(), "builds dir must be skipped");
    assert!(!project_path.join("caches").exists(), "caches dir must be skipped");
    assert_eq!(flag_value("--suite"), Some("engine"), "{args:?}");
    assert_eq!(flag_value("--format"), Some("json"), "{args:?}");
    assert_eq!(flag_value("--tag"), Some("perf"), "{args:?}");
    assert_eq!(flag_value("--id"), Some("perf::steady_state"), "{args:?}");

    let state_path = PathBuf::from(env::var("ACACIA_FAKE_TEST_STATE").expect("state path"));
    let state = fs::read_to_string(&state_path).expect("read state");
    let mut parts = state.split_whitespace();
    let alloc_bytes: u64 = parts.next().expect("alloc_bytes").parse().expect("u64");
    let passed = parts.next().expect("passed") == "passed";

    let artifact_root = env::current_dir().expect("cwd").join("artifacts");
    fs::create_dir_all(&artifact_root).expect("create artifacts");
    let status = if passed { "passed" } else { "failed" };
    let failures = if passed {
        "[]"
    } else {
        r#"[{"message":"allocated bytes budget exceeded: measured 900 bytes/frame > limit 512 over 60 frames"}]"#
    };
    let root_escaped = artifact_root.display().to_string().replace('\\', "\\\\");
    let measurement = format!(
        concat!(
            r#"{{"name":"combat.steady-state","sample_frames":60,"#,
            r#""median_frame_ms":2.0,"p95_frame_ms":3.0,"#,
            r#""allocations_per_frame":1,"allocated_bytes_per_frame":{},"#,
            r#""managed_allocated_bytes_per_frame":128,"peak_rss_growth_bytes":1048576}}"#,
        ),
        alloc_bytes,
    );
    let report = format!(
        concat!(
            r#"{{"artifact_root":"{root}","results":[{{"#,
            r#""descriptor":{{"id":"perf::steady_state"}},"status":"{status}","#,
            r#""failures":{failures},"measurements":[{measurement}]}}]}}"#,
        ),
        root = root_escaped,
        status = status,
        failures = failures,
        measurement = measurement,
    );
    fs::write(artifact_root.join("results.json"), report).expect("write results.json");
    println!(r#"{{"artifact_root":"{root_escaped}","results":[]}}"#);
    if !passed {
        process::exit(1);
    }
}
"##;

fn write_project(root: &Path, stamp: &str) {
    let dir = root.join("game-project");
    fs::create_dir_all(dir.join("builds")).unwrap();
    fs::create_dir_all(dir.join("caches")).unwrap();
    fs::write(dir.join("game.acaprj"), format!("name = \"game\"\n# {stamp}\n")).unwrap();
    fs::write(dir.join("builds/stale.bin"), "ignored build artifact").unwrap();
    fs::write(dir.join("caches/stale.cache"), "ignored cache").unwrap();
}

fn build_fake_acacia(dir: &Path) -> PathBuf {
    let source = dir.join("fake_acacia.rs");
    let binary = dir.join(format!("fake-acacia{}", env::consts::EXE_SUFFIX));
    fs::write(&source, FAKE_ACACIA_SRC).unwrap();
    let rustc = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let output = Command::new(rustc)
        .arg("--edition=2024")
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "compile fake-acacia failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    binary
}

fn write_state(path: &Path, alloc_bytes: u64, passed: bool) {
    let state = if passed { "passed" } else { "failed" };
    fs::write(path, format!("{alloc_bytes} {state}\n")).unwrap();
}

fn invoke_with_bin(root: &Path, home: &Path, bin: &Path, state: &Path, args: &[&str]) -> Output {
    let mut command: Command = super::command_help::benchmark_command();
    command
        .current_dir(root)
        .env("ACACIA_BENCH_HOME", home)
        .env("ACACIA_BENCH_PROJECT_TEST_BIN", bin)
        .env("ACACIA_FAKE_TEST_STATE", state)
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
    let fake_acacia = build_fake_acacia(tools.path());
    let state_file = tools.path().join("state.txt");
    write_state(&state_file, 256, true);

    expected(&invoke_with_bin(root, home, &fake_acacia, &state_file, &["check"]), 0);

    let record = ["record", "scene-perf", "--repeat=1", "--baseline=main", "--reason=init"];
    let recorded = invoke_with_bin(root, home, &fake_acacia, &state_file, &record);
    expected(&recorded, 0);
    let stdout = String::from_utf8_lossy(&recorded.stdout);
    assert!(
        stdout.contains("perf.steady_state.combat.steady-state.allocated_bytes_per_frame"),
        "{stdout}"
    );
    assert!(
        stdout.contains("perf.steady_state.combat.steady-state.managed_allocated_bytes_per_frame"),
        "{stdout}"
    );
    assert!(
        stdout.contains("perf.steady_state.combat.steady-state.peak_rss_growth_bytes"),
        "{stdout}"
    );

    let baseline_json = fs::read_to_string(home.join("baselines/scene-perf/main.json")).unwrap();
    assert!(
        baseline_json.contains("project-test-bin"),
        "ACACIA_BENCH_PROJECT_TEST_BIN must be recorded in provenance:\n{baseline_json}"
    );

    let gate = ["gate", "scene-perf", "--repeat=1", "--baseline=main"];
    let unchanged = invoke_with_bin(root, home, &fake_acacia, &state_file, &gate);
    expected(&unchanged, 0);
    let stdout = String::from_utf8_lossy(&unchanged.stdout);
    assert!(
        stdout.contains(
            "PASS perf.steady_state.combat.steady-state.allocated_bytes_per_frame (bytes) baseline=256 current=256"
        ),
        "{stdout}"
    );

    write_project(root, "v2-regressed");
    write_state(&state_file, 512, true);
    let regressed = invoke_with_bin(root, home, &fake_acacia, &state_file, &gate);
    expected(&regressed, 1);
    let stdout = String::from_utf8_lossy(&regressed.stdout);
    assert!(
        stdout.contains(concat!(
            "REGRESSION perf.steady_state.combat.steady-state.allocated_bytes_per_frame ",
            "(bytes) baseline=256 current=512"
        )),
        "{stdout}"
    );

    write_project(root, "v3-budget-failed");
    write_state(&state_file, 900, false);
    let failed = invoke_with_bin(root, home, &fake_acacia, &state_file, &gate);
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
