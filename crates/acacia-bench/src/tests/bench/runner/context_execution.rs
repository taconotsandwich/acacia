use super::*;
use std::{fs, process::Command};

#[test]
fn changed_runtime_context_skips_its_reference_and_preserves_independent_comparisons() {
    let root = tempfile::tempdir().unwrap();
    assert!(
        Command::new("git")
            .args(["init", "--quiet"])
            .arg(root.path())
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .status()
            .unwrap()
            .success()
    );
    let state = tempfile::tempdir().unwrap();
    let home = crate::test_support::namespace(state.path());
    let marker = state.path().join("executions.jsonl");
    let mut selection = selection(root.path(), &marker);
    let device = selection.targets[0].id.clone();
    let independent = selection.targets[1].id.clone();
    let options =
        BenchOptions::parse("run", vec!["context-set".into(), "--repeat=2".into()]).unwrap();
    assert!(!run_at(root.path(), &selection, &options, &home).unwrap());
    let path = home.join("runs/context-set.json");
    let baseline: Run = storage::read(&path).unwrap();
    assert!(
        !storage::compare_run(
            &home,
            &options.set,
            &baseline.artifact.provenance,
            "device-reference",
            Some("fixed device sample rate for context regression"),
            storage::ComparisonGate::All,
        )
        .unwrap()
    );

    let target = &mut selection.targets[0];
    target
        .metrics
        .get_mut(&Metric::from("nanoseconds"))
        .unwrap()
        .quiet = true;
    target.metric = target.metric.resolve(&target.metrics).unwrap();
    fs::write(root.path().join("device/value.txt"), "44100").unwrap();
    fs::write(&marker, "").unwrap();
    let paired = BenchOptions::parse(
        "run",
        vec![
            "context-set".into(),
            "--repeat=2".into(),
            "--baseline=device-reference".into(),
        ],
    )
    .unwrap();
    assert!(run_at(root.path(), &selection, &paired, &home).unwrap());
    let run: Run = storage::read(&path).unwrap();
    let device_sample = run
        .samples
        .iter()
        .find(|sample| run.sample_targets[&sample.id] == device)
        .unwrap();
    let reason = device_sample.inconclusive.as_ref().unwrap();
    let key = format!(
        "{}audio-sample-rate",
        storage::target_prefix("runtime", &device)
    );
    assert!(reason.contains(&key), "{reason}");
    assert!(
        reason.contains("48000") && reason.contains("44100"),
        "{reason}"
    );
    assert!(device_sample.failed.is_none());
    assert_eq!(device_sample.values, [100.0, 100.0]);
    let context_reason =
        storage::environment_difference(&run.artifact, &baseline.artifact, &device, true).unwrap();
    assert!(reason.contains(&context_reason), "{reason}");
    assert!(reason.contains("--quiet"), "{reason}");
    let independent_sample = run
        .samples
        .iter()
        .find(|sample| run.sample_targets[&sample.id] == independent)
        .unwrap();
    assert!(independent_sample.failed.is_none());
    assert!(independent_sample.inconclusive.is_none());
    let references = run.reference.as_ref().unwrap();
    assert_eq!(references.len(), 1);
    assert_eq!(references[0].id, independent_sample.id);
    assert_eq!(
        super::super::super::super::metrics::compare(&references[0], independent_sample).unwrap(),
        super::super::super::super::metrics::Verdict::Pass
    );
    let calls = fs::read_to_string(&marker).unwrap();
    let calls = calls
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 7);
    assert_eq!(
        calls
            .iter()
            .filter(|call| call["sample_rate"] == "44100")
            .count(),
        3,
        "candidate warmup and two candidate measurements must run"
    );
    assert!(
        calls.iter().all(|call| call["sample_rate"] != "48000"),
        "changed context must skip reference warmup and measurements: {calls:?}"
    );
    assert_eq!(
        calls
            .iter()
            .filter(|call| call["sample_rate"] == "independent")
            .count(),
        4,
        "the independent target must run both candidate and reference twice"
    );
    assert!(
        storage::compare_run(
            &home,
            &options.set,
            &run.artifact.provenance,
            "device-reference",
            None,
            storage::ComparisonGate::All,
        )
        .unwrap()
    );
}

fn selection(root: &Path, marker: &Path) -> BenchmarkSelection {
    let script = r#"import json
import os
from pathlib import Path
import sys

case, metric, marker = sys.argv[1:]
sample_rate = Path(__file__).with_name("value.txt").read_text()
with open(marker, "a") as output:
    output.write(json.dumps({"case": case, "sample_rate": sample_rate}) + "\n")
with open(os.environ["ACACIA_BENCH_OUTPUT"], "a") as output:
    output.write(json.dumps({"context": "audio-sample-rate", "value": sample_rate}) + "\n")
    output.write(json.dumps({"case": case, "metric": metric, "value": 100}) + "\n")
"#;
    for (directory, value) in [("device", "48000"), ("independent", "independent")] {
        let directory = root.join(directory);
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("workload.py"), script).unwrap();
        fs::write(directory.join("value.txt"), value).unwrap();
    }
    let mut registry = crate::test_support::registry(
        r#"
            schema_version = 1
            sets = ["context-set"]
            [[targets]]
            id = "device"
            sets = ["context-set"]
            runner = "command"
            source = "device"
            command = ["python3", "{output}/device/workload.py", "device.work", "nanoseconds"]
            metric = "nanoseconds"
            cases = ["device.work"]
            [[targets]]
            id = "independent"
            sets = ["context-set"]
            runner = "command"
            source = "independent"
            command = ["python3", "{output}/independent/workload.py", "independent.work", "count"]
            metric = "count"
            cases = ["independent.work"]
        "#,
    )
    .unwrap();
    let target = registry.targets.get_mut("device").unwrap();
    let definition = target
        .metrics
        .get_mut(&Metric::from("nanoseconds"))
        .unwrap();
    definition.quiet = false;
    definition.paired = false;
    definition.minimum_repeats = 1;
    target.metric = target.metric.resolve(&target.metrics).unwrap();
    for target in registry.targets.values_mut() {
        target
            .command
            .as_mut()
            .unwrap()
            .push(marker.to_string_lossy().into_owned());
    }
    registry.select("context-set").unwrap()
}
