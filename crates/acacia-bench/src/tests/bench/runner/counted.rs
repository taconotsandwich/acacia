use super::*;
use crate::bench::prepare::resolve_program;
use acacia_bench::registry::{BenchmarkRegistry, Capability};
use std::{fs, path::Path};

/// Ends only once the case it names as its partner runs as well.
const MEETING: &str = r#"
import json, os, sys, time
from pathlib import Path
name, partner = sys.argv[1:]
Path(name).touch()
deadline = time.monotonic() + 60
while not Path(partner).exists():
    if time.monotonic() > deadline:
        sys.exit(f"{name} ran alone")
    time.sleep(0.005)
with open(os.environ["ACACIA_BENCH_OUTPUT"], "a") as output:
    output.write(json.dumps({"case": name, "metric": "count", "value": len(name)}) + "\n")
"#;

fn meeting_target() -> BenchmarkTarget {
    crate::test_support::registry(
        r#"
sets = ["core"]
[[targets]]
id = "meeting"
sets = ["core"]
runner = "command"
source = "meeting.py"
command = ["python3", "{output}/meeting.py"]
metric = "count"
cases = ["a.one", "a.three", "b.four", "b.seventh"]
"#,
    )
    .unwrap()
    .targets
    .remove("meeting")
    .unwrap()
}

fn meeting_program(directory: &Path, target: &BenchmarkTarget, name: &str, partner: &str) -> Program {
    Program {
        target: target.id.clone(),
        executable: resolve_program(target, "python3").unwrap(),
        arguments: vec!["meeting.py".into(), name.into(), partner.into()],
        environment: BTreeMap::new(),
        working_directory: directory.to_path_buf(),
    }
}

#[test]
fn measurements_run_at_the_same_time_and_each_keeps_its_own_result() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(directory.path().join("meeting.py"), MEETING).unwrap();
    let target = meeting_target();
    let pairs = [
        ("a.one", "a.three"),
        ("a.three", "a.one"),
        ("b.four", "b.seventh"),
        ("b.seventh", "b.four"),
    ];
    let programs = pairs.map(|(name, partner)| meeting_program(directory.path(), &target, name, partner));
    let measurements = pairs
        .iter()
        .zip(&programs)
        .map(|(&(case, _), program)| Measurement {
            target: &target,
            program,
            case,
            folder: directory.path().join("raw").join(case),
        })
        .collect();

    let mut results = collect(measurements, 2);

    assert_eq!(results.len(), pairs.len());
    for (case, _) in pairs {
        let batch = results
            .remove(&directory.path().join("raw").join(case))
            .unwrap()
            .unwrap();
        assert_eq!(batch.samples.len(), 1, "{case}");
        assert_eq!(batch.samples[0].id, case);
        assert_eq!(batch.samples[0].values, [case.len() as f64], "{case}");
    }
}

#[test]
fn a_failed_measurement_leaves_the_others_their_results() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(directory.path().join("meeting.py"), MEETING).unwrap();
    let target = meeting_target();
    let missing = Program {
        executable: directory.path().join("missing"),
        ..meeting_program(directory.path(), &target, "a.one", "a.one")
    };
    let working = meeting_program(directory.path(), &target, "a.three", "a.three");
    let measurement = |program, case| Measurement {
        target: &target,
        program,
        case,
        folder: directory.path().join("raw").join(case),
    };

    let results = collect(
        vec![measurement(&missing, "a.one"), measurement(&working, "a.three")],
        1,
    );

    let error = results[&directory.path().join("raw/a.one")].as_ref().err().unwrap();
    assert!(error.contains("prepared program is missing"), "{error}");
    assert_eq!(
        results[&directory.path().join("raw/a.three")].as_ref().unwrap().samples[0].values,
        [7.0]
    );
    assert!(collect(Vec::new(), 4).is_empty());
}

fn registry(runner: &str, metric: &str) -> BenchmarkRegistry {
    let mut registry = crate::test_support::registry(&format!(
        r#"
sets = ["core"]
[[targets]]
id = "work"
sets = ["core"]
runner = "{runner}"
package = "package"
bench = "bench"
metric = "{metric}"
cases = ["core.case"]
"#
    ))
    .unwrap();
    for (name, probe) in [("tool", None), ("device", Some("device".to_owned()))] {
        registry.capabilities.insert(
            name.into(),
            Capability {
                probe,
                ..Default::default()
            },
        );
    }
    registry
}

#[test]
fn only_counted_targets_without_a_device_run_side_by_side() {
    for (runner, metric, capabilities, expected) in [
        ("cargo-instructions", "instructions", vec![], true),
        ("cargo-instructions", "instructions", vec!["tool"], true),
        ("cargo-instructions", "instructions", vec!["tool", "device"], false),
        ("cargo-criterion", "nanoseconds", vec![], false),
    ] {
        let mut registry = registry(runner, metric);
        let target = registry.targets.get_mut("work").unwrap();
        target.capabilities = capabilities.iter().map(ToString::to_string).collect();
        let selection = registry.select("core").unwrap();
        assert_eq!(
            side_by_side(&selection, &selection.targets[0]),
            expected,
            "{runner} {capabilities:?}"
        );
    }
}

#[test]
fn as_many_cases_run_as_the_cores_and_the_free_memory_hold() {
    assert_eq!(fitting(16, 64 * CASE_MEMORY_KIB), 16);
    assert_eq!(fitting(16, 5 * CASE_MEMORY_KIB), 5);
    assert_eq!(fitting(16, 5 * CASE_MEMORY_KIB - 1), 4);
    assert_eq!(fitting(16, 0), 1);
}
