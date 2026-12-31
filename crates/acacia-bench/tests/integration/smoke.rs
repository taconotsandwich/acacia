use super::baseline_all::{expected, invoke, workspace};
use std::{fs, path::Path};

const REGISTRY: &str = r#"sets=["fixture"]
[capabilities.absent-host]
platforms=["unsupported-host"]
[[targets]]
id="counted"
sets=["fixture"]
runner="command"
source="workload.py"
command=["python3","{output}/workload.py","counted"]
cases=["counted.first","counted.second"]
metric="instructions"
[[targets]]
id="timed"
sets=["fixture"]
runner="command"
source="workload.py"
command=["python3","{output}/workload.py","timed"]
cases=["timed.latency"]
metric="nanoseconds"
bounds=[{case="timed.latency",metric="nanoseconds",maximum=1}]
[[targets]]
id="absent"
sets=["fixture"]
runner="command"
source="workload.py"
command=["python3","{output}/workload.py","absent"]
cases=["absent.work"]
metric="count"
capabilities=["absent-host"]
"#;

/// A workload that refuses to run under Valgrind, takes the case of a counted
/// target from its environment, and writes a time over the bound of `timed`.
fn write_workload(root: &Path, timed_exit: u8) {
    let source = format!(
        r#"import json, os, sys
if "vgpreload" in os.environ.get("LD_PRELOAD", ""):
    sys.exit("started under Valgrind")
if sys.argv[1] == "counted":
    case = os.environ["ACACIA_BENCH_CASE"]
    print("counted case " + case)
    if case not in ("counted.first", "counted.second"):
        sys.exit("unknown case " + case)
else:
    if {timed_exit}:
        print("the workload broke")
        sys.exit({timed_exit})
    with open(os.environ["ACACIA_BENCH_OUTPUT"], "a") as output:
        output.write(json.dumps({{"case": "timed.latency", "metric": "nanoseconds", "value": 5}}) + "\n")
"#
    );
    fs::write(root.join("workload.py"), source).unwrap();
}

#[test]
fn a_smoke_run_starts_every_available_case_once_and_judges_no_value() {
    let workspace = workspace();
    let storage = tempfile::tempdir().unwrap();
    let (root, home) = (workspace.path(), storage.path());
    fs::write(
        root.join("benchmarks.toml"),
        crate::test_support::registry_text(REGISTRY).unwrap(),
    )
    .unwrap();
    write_workload(root, 0);

    let passed = invoke(root, home, &["smoke", "fixture"]);
    expected(&passed, 0);
    let output = String::from_utf8_lossy(&passed.stdout);
    for line in [
        "STARTED counted.first\n",
        "STARTED counted.second\n",
        "STARTED timed\n",
        "UNAVAILABLE absent:",
        "SMOKE started=3 failed=0 unavailable targets=1\n",
    ] {
        assert!(output.contains(line), "{line}: {output}");
    }
    assert!(!output.contains("LIMIT"), "{output}");
    assert!(!output.contains("RESULT"), "{output}");
    expected(&invoke(root, home, &["show", "fixture"]), 1);

    let nothing = invoke(root, home, &["smoke", "absent"]);
    expected(&nothing, 1);
    let error = String::from_utf8_lossy(&nothing.stderr);
    assert!(error.contains("no benchmark workload can run on this host"), "{error}");

    write_workload(root, 7);
    let broken = invoke(root, home, &["smoke", "fixture"]);
    expected(&broken, 1);
    let output = String::from_utf8_lossy(&broken.stdout);
    assert!(output.contains("STARTED counted.first\n"), "{output}");
    assert!(output.contains("FAILED timed: "), "{output}");
    assert!(output.contains("the workload broke"), "{output}");
    assert!(
        output.contains("SMOKE started=2 failed=1 unavailable targets=1\n"),
        "{output}"
    );
    let error = String::from_utf8_lossy(&broken.stderr);
    assert!(error.contains("did not build or did not run to its end"), "{error}");
}

#[test]
fn a_smoke_run_takes_a_profile_and_no_measuring_option() {
    let workspace = workspace();
    let storage = tempfile::tempdir().unwrap();
    let (root, home) = (workspace.path(), storage.path());
    for option in ["--repeat=1", "--quiet", "--baseline=main"] {
        let refused = invoke(root, home, &["smoke", "fixture", option]);
        expected(&refused, 1);
        let error = String::from_utf8_lossy(&refused.stderr);
        assert!(error.contains("bench smoke does not use"), "{option}: {error}");
    }
}
