use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn command(root: &Path, home: &Path, args: &[&str]) -> Command {
    let mut command = super::command_help::benchmark_command();
    command.current_dir(root).env("ACACIA_BENCH_HOME", home).args(args);
    command
}
fn invoke(root: &Path, home: &Path, args: &[&str]) -> Output {
    command(root, home, args).output().unwrap()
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
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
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
    let registry = r#"sets=["smoke"]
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
    let registry = crate::test_support::registry_text(registry).unwrap();
    let declared = crate::test_support::registry(&registry).unwrap();
    let timed = declared
        .targets
        .values()
        .find(|target| !target.bounds.is_empty())
        .unwrap();
    let counter = declared
        .targets
        .values()
        .find(|target| target.bounds.is_empty() && target.capabilities.is_empty())
        .unwrap();
    assert_eq!(counter.metric, crate::test_support::metric("count"));
    let timed_case = &timed.cases[0];
    let counter_case = &counter.cases[0];
    fs::write(root.join("benchmarks.toml"), &registry).unwrap();
    expected(&invoke(root, home, &["check"]), 0);
    expected(&invoke(root, home, &["build", "all"]), 0);
    let run = invoke(root, home, &["run", "all", "--repeat=1"]);
    expected(&run, 3);
    let text = String::from_utf8_lossy(&run.stdout);
    assert!(text.contains(&format!("MEASURE {}", timed.id)), "{text}");
    let counted = format!("VALUE {counter_case} (count) median=1 min=1 max=1 n=1");
    assert!(text.contains(&counted), "{text}");
    assert!(
        text.contains(&format!("VALUE {timed_case} (nanoseconds) median=")),
        "{text}"
    );
    let shown = invoke(root, home, &["show", "all"]);
    expected(&shown, 0);
    let text = String::from_utf8_lossy(&shown.stdout);
    assert!(text.contains("RESULT ") && text.contains(&counted), "{text}");
    assert!(!text.contains("MEASURE"), "{text}");
    let uncounted = invoke(root, home, &["functions", counter_case]);
    expected(&uncounted, 1);
    let text = String::from_utf8_lossy(&uncounted.stderr);
    assert!(
        text.contains(&format!("{counter_case} has no Callgrind output")),
        "{text}"
    );
    let unmeasured = invoke(root, home, &["show", "smoke"]);
    expected(&unmeasured, 1);
    let text = String::from_utf8_lossy(&unmeasured.stderr);
    assert!(text.contains("no run of smoke"), "{text}");
    let accepted = invoke(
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
    );
    expected(&accepted, 0);
    let text = String::from_utf8_lossy(&accepted.stdout);
    assert!(text.contains(&format!("ABSENT {timed_case}:nanoseconds:")), "{text}");
    assert!(text.contains("UNAVAILABLE"), "{text}");
    let path = home.join("baselines/all/round-three.json");
    let baseline: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(baseline["run"]["samples"].as_array().unwrap().len(), 1);
    assert_eq!(baseline["run"]["samples"][0]["id"], *counter_case);
    assert_eq!(
        baseline["run"]["absent"].as_object().unwrap().len(),
        declared.targets.len() - 1
    );
    let compared = invoke(root, home, &["compare", "all", "--baseline", "round-three"]);
    expected(&compared, 3);
    let text = String::from_utf8_lossy(&compared.stdout);
    assert!(
        text.contains(&format!(
            "PASS {counter_case} (count) baseline=1 current=1 change=+0.00%"
        )),
        "{text}"
    );
    assert!(text.contains(&format!("no baseline yet for {timed_case}")), "{text}");
    assert!(text.contains("--quiet"), "{text}");
    assert!(text.contains("re-run without --baseline"), "{text}");
    let paired = invoke(root, home, &["run", "all", "--repeat=1", "--baseline", "round-three"]);
    expected(&paired, 3);
    let text = String::from_utf8_lossy(&paired.stdout);
    assert!(text.contains("re-run without --baseline"), "{text}");
    assert!(text.contains("--quiet"), "{text}");
    assert!(!text.contains("baseline=None"), "{text}");
    for args in [
        ["run", counter.id.as_str(), "--repeat=1", "--baseline=round-three"].as_slice(),
        ["compare", counter.id.as_str(), "--baseline=round-three"].as_slice(),
    ] {
        let mut command = command(root, home, args);
        for width in ["CARGO_BUILD_JOBS", "RUST_TEST_THREADS", "ACACIA_CHECK_JOBS"] {
            command.env(width, "3");
        }
        let single = command.env("ACACIA_CHECK_RATIO", "1:1").output().unwrap();
        expected(&single, 0);
        let text = String::from_utf8_lossy(&single.stdout);
        assert!(
            text.contains(&format!("BASELINE {}: {}", counter.id, path.display())),
            "{text}"
        );
        if args[0] == "compare" {
            assert!(
                text.contains(&format!("PASS {counter_case} (count) baseline=1 current=1")),
                "{text}"
            );
        }
    }
    let original = fs::read(&path).unwrap();
    let mut changed: toml::Value = toml::from_str(&registry).unwrap();
    let target = changed["targets"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|target| target["id"].as_str() == Some(&timed.id))
        .unwrap();
    let bound = target["bounds"][0].as_table_mut().unwrap();
    bound.remove("minimum");
    bound.insert("maximum".into(), toml::Value::Integer(0));
    fs::write(root.join("benchmarks.toml"), toml::to_string(&changed).unwrap()).unwrap();
    let failed = invoke(root, home, &["run", "all", "--repeat=1"]);
    expected(&failed, 1);
    assert!(String::from_utf8_lossy(&failed.stdout).contains(&format!("LIMIT {timed_case}")));
    assert_eq!(fs::read(&path).unwrap(), original);
    let partial = invoke(
        root,
        home,
        &[
            "compare",
            "all",
            "--baseline",
            "limited",
            "--set-baseline",
            "--reason",
            "Preserve unaffected counters despite a breached limit",
        ],
    );
    expected(&partial, 1);
    let text = String::from_utf8_lossy(&partial.stdout);
    assert!(
        text.contains(&format!("ABSENT {timed_case}:nanoseconds: limit breached")),
        "{text}"
    );
    let limited: Value = serde_json::from_slice(&fs::read(home.join("baselines/all/limited.json")).unwrap()).unwrap();
    assert_eq!(limited["run"]["samples"].as_array().unwrap().len(), 1);
    assert_eq!(limited["run"]["samples"][0]["id"], *counter_case);
    assert!(
        limited["run"]["absent"][format!("{timed_case}:nanoseconds")]
            .as_str()
            .unwrap()
            .contains("limit breached")
    );
}

#[cfg(unix)]
#[test]
fn dotnet_example_build_does_not_compile_callgrind_shim() {
    use std::os::unix::fs::PermissionsExt;
    let workspace = tempfile::tempdir().unwrap();
    let storage = tempfile::tempdir().unwrap();
    let bin = tempfile::tempdir().unwrap();
    let root = workspace.path();
    fs::create_dir_all(root.join("crates")).unwrap();
    fs::write(root.join("Cargo.toml"), "[workspace]\nmembers=[]\n").unwrap();
    assert!(
        Command::new("git")
            .args(["init", "--quiet"])
            .arg(root)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .status()
            .unwrap()
            .success()
    );
    fs::write(root.join("Managed.csproj"), "<Project Sdk=\"Microsoft.NET.Sdk\"/>\n").unwrap();
    fs::write(root.join("Program.cs"), "[\"managed.case\"] = () => {};\n").unwrap();
    let registry = r#"sets=["managed-set"]
[[targets]]
id="managed"
sets=["managed-set"]
runner="dotnet-example"
project="Managed.csproj"
cases=["managed.case"]
metric="nanoseconds"
"#;
    let registry = crate::test_support::registry_text(registry).unwrap();
    fs::write(root.join("benchmarks.toml"), registry).unwrap();
    let dotnet = bin.path().join("dotnet");
    fs::write(
        &dotnet,
        concat!(
            "#!/bin/sh\n",
            "if [ \"$1\" = \"--version\" ]; then echo 8.0.0; exit 0; fi\n",
            "out=\nprev=\n",
            "for arg in \"$@\"; do\n",
            "  if [ \"$prev\" = \"--output\" ]; then out=$arg; fi\n",
            "  prev=$arg\n",
            "done\n",
            "mkdir -p \"$out\"\n",
            ": > \"$out/Managed\"\n",
            "chmod +x \"$out/Managed\"\n",
        ),
    )
    .unwrap();
    fs::set_permissions(&dotnet, fs::Permissions::from_mode(0o755)).unwrap();
    let mut paths = vec![bin.path().to_path_buf()];
    if let Some(existing) = std::env::var_os("PATH") {
        paths.extend(std::env::split_paths(&existing));
    }
    let path = std::env::join_paths(paths).unwrap();
    let output = super::command_help::benchmark_command()
        .current_dir(root)
        .env("ACACIA_BENCH_HOME", storage.path())
        .env("PATH", path)
        .args(["build", "managed-set"])
        .output()
        .unwrap();
    expected(&output, 0);
}
