use super::*;
use std::{fs, process::Command};

fn setup() -> (tempfile::TempDir, BenchmarkTarget) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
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
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/command-workload.py");
    fs::copy(fixture, root.join("workload.py")).unwrap();
    let target = crate::test_support::registry(
        r#"
sets = ["external-set"]
[[targets]]
id = "external"
sets = ["external-set"]
runner = "command"
build = ["python3", "{root}/workload.py", "build", "{output}"]
command = ["python3", "{output}/workload.py", "run"]
source = "workload.py"
metric = "count"
cases = ["external.work"]
"#,
    )
    .unwrap()
    .targets
    .into_values()
    .next()
    .unwrap();
    (directory, target)
}

#[test]
fn fresh_run_builds_and_a_failed_build_publishes_a_failed_sample() {
    let (directory, target) = setup();
    let storage_directory = tempfile::tempdir().unwrap();
    let home_path = crate::test_support::namespace(storage_directory.path());
    let home = home_path.as_path();
    let mut selection = BenchmarkSelection {
        targets: vec![target],
        ..Default::default()
    };
    let options = BenchOptions::parse("run", vec!["external-set".into(), "--repeat=1".into()]).unwrap();
    assert!(!run_at(directory.path(), &selection, &options, home).unwrap());
    let key = "external-set";
    let path = home.join("runs").join(format!("{key}.json"));
    let run: Run = storage::read(&path).unwrap();
    assert_eq!(run.samples[0].values, [1.0]);
    selection.targets[0].build = Some(vec!["missing-build-command".into()]);
    assert!(run_at(directory.path(), &selection, &options, home).is_err());
    let failed: Run = storage::read(&path).unwrap();
    assert_ne!(failed.id, run.id);
    assert!(failed.samples[0].values.is_empty());
    assert!(
        failed.samples[0]
            .failed
            .as_ref()
            .unwrap()
            .contains("missing-build-command")
    );
}

#[test]
fn single_sample_absolute_failure_is_published_and_fails_the_run() {
    let (directory, mut target) = setup();
    let storage_directory = tempfile::tempdir().unwrap();
    let home_path = crate::test_support::namespace(storage_directory.path());
    let home = home_path.as_path();
    target.bounds.push(super::super::super::registry::MetricBounds {
        case: "external.work".into(),
        metric: crate::test_support::metric("count"),
        minimum: None,
        maximum: Some(0.0),
    });
    let selection = BenchmarkSelection {
        targets: vec![target],
        ..Default::default()
    };
    let options = BenchOptions::parse("run", vec!["external-set".into(), "--repeat=1".into()]).unwrap();
    assert!(
        run_at(directory.path(), &selection, &options, home)
            .unwrap_err()
            .contains("absolute limit")
    );
    let run: Run = storage::read(&home.join("runs").join(format!("{}.json", options.set))).unwrap();
    assert!(
        super::super::super::metrics::absolute(&run.samples[0])
            .unwrap()
            .is_some()
    );
}

#[test]
fn failed_workloads_publish_completed_targets_and_continue_repeats() {
    let (root, target) = setup();
    let storage_directory = tempfile::tempdir().unwrap();
    let home_path = crate::test_support::namespace(storage_directory.path());
    let home = home_path.as_path();
    let mut broken = target.clone();
    broken.id = format!("{}-broken", target.id);
    broken.cases = vec![format!("{}.broken", target.cases[0])].into();
    broken.source = Some("broken.py".into());
    broken.build = None;
    broken.command = Some(vec!["python3".into(), "{output}/broken.py".into()]);
    fs::write(
        root.path().join("broken.py"),
        "raise RuntimeError('deliberate workload failure')\n",
    )
    .unwrap();
    let mut after = target.clone();
    after.id = format!("{}-after", target.id);
    after.cases = vec![format!("{}.after", target.cases[0])].into();
    after.source = Some("after.py".into());
    after.build = None;
    after.command = Some(vec!["python3".into(), "{output}/after.py".into(), "run".into()]);
    let script = fs::read_to_string(root.path().join("workload.py"))
        .unwrap()
        .replace(&target.cases[0], &after.cases[0]);
    fs::write(root.path().join("after.py"), script).unwrap();
    let selection = BenchmarkSelection {
        targets: vec![target.clone(), broken.clone(), after.clone()],
        ..Default::default()
    };
    let options = BenchOptions::parse("run", vec![target.sets[0].clone(), "--repeat=2".into()]).unwrap();
    assert!(
        run_at(root.path(), &selection, &options, home)
            .unwrap_err()
            .contains("workload failed")
    );
    let run: Run = storage::read(&home.join("runs").join(format!("{}.json", options.set))).unwrap();
    for complete in [&target, &after] {
        let sample = run
            .samples
            .iter()
            .find(|sample| sample.id == complete.cases[0])
            .unwrap();
        assert_eq!(sample.values, [1.0, 1.0]);
        assert!(sample.failed.is_none());
    }
    let failure = run.samples.iter().find(|sample| sample.id == broken.cases[0]).unwrap();
    assert!(failure.failed.as_ref().unwrap().contains("deliberate workload failure"));
    assert!(failure.inconclusive.is_none());
    for repeat in 0..options.repeat {
        assert!(
            home.join("raw")
                .join(&run.id)
                .join(&broken.id)
                .join(&broken.id)
                .join(repeat.to_string())
                .join("candidate/stderr.txt")
                .is_file()
        );
    }
}

#[test]
fn a_noisy_run_publishes_a_warmup_failure_and_keeps_measuring() {
    let (root, mut target) = setup();
    let storage_directory = tempfile::tempdir().unwrap();
    let home_path = crate::test_support::namespace(storage_directory.path());
    let home = home_path.as_path();
    target.metric = crate::test_support::metric("nanoseconds");
    target.cases = vec!["external.timed".into()].into();
    target.command.as_mut().unwrap()[2] = "timed".into();
    let script = root.path().join("workload.py");
    let text = fs::read_to_string(&script).unwrap();
    fs::write(&script, format!("{text}\nif sys.argv[1] == 'timed':\n    marker=Path.cwd() / 'failed-warmup'\n    if not marker.exists():\n        marker.write_text('attempted')\n        raise RuntimeError('deliberate warmup failure')\n")).unwrap();
    let case = target.cases[0].clone();
    let options = BenchOptions::parse("run", vec![target.sets[0].clone(), "--repeat=2".into()]).unwrap();
    let selection = BenchmarkSelection {
        targets: vec![target],
        ..Default::default()
    };
    assert!(
        run_at(root.path(), &selection, &options, home)
            .unwrap_err()
            .contains("workload failed")
    );
    let run: Run = storage::read(&home.join("runs").join(format!("{}.json", options.set))).unwrap();
    let sample = run.samples.iter().find(|sample| sample.id == case).unwrap();
    assert!(sample.failed.as_ref().unwrap().contains("deliberate warmup failure"));
    assert!(sample.inconclusive.is_some());
    assert_eq!(sample.values.len(), options.repeat);
    assert!(sample.values.iter().all(|value| *value > 0.0));
    assert!(matches!(
        super::super::super::metrics::absolute(sample).unwrap(),
        Some(super::super::super::metrics::Verdict::Failed(reason))
            if reason.contains("deliberate warmup failure")
    ));
}

#[cfg(not(target_os = "macos"))]
#[test]
fn unavailable_targets_do_not_prevent_other_results_from_being_published() {
    let (directory, target) = setup();
    let storage_directory = tempfile::tempdir().unwrap();
    let home_path = crate::test_support::namespace(storage_directory.path());
    let home = home_path.as_path();
    let mut unavailable = target.clone();
    unavailable.id = "mac-only".into();
    unavailable.cases = vec!["mac.work".into()].into();
    unavailable.capabilities = vec!["macos".into()];
    let selection = BenchmarkSelection {
        targets: vec![unavailable, target],
        capabilities: BTreeMap::from([(
            "macos".into(),
            acacia_bench::registry::Capability {
                platforms: vec!["macos".into()],
                ..Default::default()
            },
        )]),
        ..Default::default()
    };
    let options = BenchOptions::parse("run", vec!["external-set".into(), "--repeat=1".into()]).unwrap();
    assert!(run_at(directory.path(), &selection, &options, home).unwrap());
    let key = "external-set";
    let run: Run = storage::read(&home.join("runs").join(format!("{key}.json"))).unwrap();
    assert!(
        run.samples
            .iter()
            .any(|sample| sample.id == "external.work" && sample.values == [1.0])
    );
    assert!(run.samples.iter().any(|sample| {
        sample.id == "mac.work" && sample.inconclusive.as_ref().unwrap().contains("UNAVAILABLE macos")
    }));
}

#[test]
fn timed_targets_execute_without_quiet_and_enforce_both_bounds() {
    for (minimum, maximum, fails) in [
        (Some(1.0), None, false),
        (Some(1e15), None, true),
        (None, Some(0.0), true),
    ] {
        let (root, mut target) = setup();
        let storage_directory = tempfile::tempdir().unwrap();
        let home_path = crate::test_support::namespace(storage_directory.path());
        let home = home_path.as_path();
        target.metric = crate::test_support::metric("nanoseconds");
        target.cases = vec!["external.timed".into()].into();
        target.command.as_mut().unwrap()[2] = "timed".into();
        target.bounds = vec![super::super::super::registry::MetricBounds {
            case: target.cases[0].clone(),
            metric: crate::test_support::metric("nanoseconds"),
            minimum,
            maximum,
        }];
        let selection = BenchmarkSelection {
            targets: vec![target],
            ..Default::default()
        };
        let options = BenchOptions::parse("run", vec!["timed-set".into(), "--repeat=1".into()]).unwrap();
        let result = run_at(root.path(), &selection, &options, home);
        if fails {
            assert!(result.unwrap_err().contains("absolute limit"));
        } else {
            assert!(result.unwrap());
        }
        let key = "timed-set";
        let run: Run = storage::read(&home.join("runs").join(format!("{key}.json"))).unwrap();
        assert!(run.samples[0].values[0] > 0.0);
        assert!(run.samples[0].inconclusive.is_some());
    }
}

#[test]
fn reference_uses_its_own_prepared_directory() {
    let (root, target) = setup();
    let storage_directory = tempfile::tempdir().unwrap();
    let home_path = crate::test_support::namespace(storage_directory.path());
    let home = home_path.as_path();
    fs::write(root.path().join("value.txt"), "1").unwrap();
    let selection = BenchmarkSelection {
        targets: vec![target],
        ..Default::default()
    };
    let mut options = BenchOptions::parse("run", vec!["paired".into(), "--repeat=1".into()]).unwrap();
    run_at(root.path(), &selection, &options, home).unwrap();
    let key = "paired";
    storage::compare_run(
        home,
        key,
        &super::super::super::provenance::source(root.path()).unwrap(),
        "reviewed",
        Some("Validate reference input isolation"),
        storage::ComparisonGate::All,
    )
    .unwrap();
    fs::write(root.path().join("value.txt"), "2").unwrap();
    options.baseline = Some("reviewed".into());
    run_at(root.path(), &selection, &options, home).unwrap();
    let run: Run = storage::read(&home.join("runs").join(format!("{key}.json"))).unwrap();
    assert_eq!(run.samples[0].values, [2.0]);
    assert_eq!(run.reference.unwrap()[0].values, [1.0]);
}

#[test]
fn command_without_build_is_staged_and_mutation_does_not_change_prepared_inputs() {
    let (root, mut target) = setup();
    let storage_directory = tempfile::tempdir().unwrap();
    let home_path = crate::test_support::namespace(storage_directory.path());
    let home = home_path.as_path();
    target.build = None;
    let selection = BenchmarkSelection {
        targets: vec![target],
        ..Default::default()
    };
    let options = BenchOptions::parse("run", vec!["no-build".into(), "--repeat=1".into()]).unwrap();
    assert!(!run_at(root.path(), &selection, &options, home).unwrap());
    let run: Run = storage::read(&home.join("runs/no-build.json")).unwrap();
    let original = fs::read(run.artifact.programs[0].working_directory.join("workload.py")).unwrap();
    let workspace = super::super::super::runner::workspace::Workspace::new(home, "private").unwrap();
    let programs = workspace.prepare(home, &run.artifact, "candidate").unwrap();
    let script = programs[0].working_directory.join("workload.py");
    fs::write(&script, "mutated working input").unwrap();
    assert_eq!(
        fs::read(run.artifact.programs[0].working_directory.join("workload.py")).unwrap(),
        original
    );
    super::super::super::prepare::cache::verify_artifact(home, &run.artifact).unwrap();
    drop(workspace);
    assert!(!home.join("workspaces/private").exists());
}

#[test]
fn a_warmup_limit_breach_cannot_be_discarded() {
    let (root, mut target) = setup();
    let storage_directory = tempfile::tempdir().unwrap();
    let home_path = crate::test_support::namespace(storage_directory.path());
    let home = home_path.as_path();
    target.metric = crate::test_support::metric("nanoseconds");
    target.cases = vec!["external.timed".into()].into();
    target.command.as_mut().unwrap()[2] = "timed-warmup-breach".into();
    target.bounds = vec![acacia_bench::registry::MetricBounds {
        case: target.cases[0].clone(),
        metric: crate::test_support::metric("nanoseconds"),
        minimum: Some(1e6),
        maximum: None,
    }];
    let selection = BenchmarkSelection {
        targets: vec![target],
        ..Default::default()
    };
    let options = BenchOptions::parse("run", vec!["warmup".into(), "--repeat=1".into()]).unwrap();
    assert!(
        run_at(root.path(), &selection, &options, home)
            .unwrap_err()
            .contains("absolute limit")
    );
    let run: Run = storage::read(&home.join("runs/warmup.json")).unwrap();
    assert_eq!(run.samples[0].values[0], 0.0);
    assert!(run.samples[0].values[1] >= 1e6);
}

#[cfg(unix)]
#[test]
fn executable_permission_changes_refresh_a_preparation_that_could_not_start() {
    use std::os::unix::fs::PermissionsExt;
    let (root, mut target) = setup();
    let storage_directory = tempfile::tempdir().unwrap();
    let home_path = crate::test_support::namespace(storage_directory.path());
    let home = home_path.as_path();
    let script = root.path().join("workload.py");
    let text = fs::read_to_string(&script).unwrap();
    acacia_process_supervisor::write_executable(&script, format!("#!/usr/bin/env python3\n{text}").as_bytes()).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o644)).unwrap();
    target.build = None;
    target.command = Some(vec!["{output}/workload.py".into(), "run".into()]);
    let selection = BenchmarkSelection {
        targets: vec![target],
        ..Default::default()
    };
    let options = BenchOptions::parse("run", vec!["permissions".into(), "--repeat=1".into()]).unwrap();
    assert!(run_at(root.path(), &selection, &options, home).is_err());
    let failed: Run = storage::read(&home.join("runs/permissions.json")).unwrap();
    assert!(failed.samples[0].values.is_empty());
    assert!(failed.samples[0].failed.as_ref().unwrap().contains("not executable"));
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!run_at(root.path(), &selection, &options, home).unwrap());
    let run: Run = storage::read(&home.join("runs/permissions.json")).unwrap();
    assert_eq!(run.samples[0].values, [1.0]);
}

#[test]
fn paired_reference_keeps_its_saved_bounds_when_candidate_bounds_change() {
    let (directory, mut target) = setup();
    target.bounds.push(acacia_bench::registry::MetricBounds {
        case: target.cases[0].clone(),
        metric: target.metric.clone(),
        minimum: Some(1.0),
        maximum: None,
    });
    let temporary = tempfile::tempdir().unwrap();
    let home = crate::test_support::namespace(temporary.path());
    let mut selection = BenchmarkSelection {
        targets: vec![target],
        ..Default::default()
    };
    let mut options = BenchOptions::parse("run", vec!["external-set".into(), "--repeat=1".into()]).unwrap();
    assert!(!run_at(directory.path(), &selection, &options, &home).unwrap());
    let run: Run = storage::read(&home.join("runs/external-set.json")).unwrap();
    storage::compare_run(
        &home,
        "external-set",
        &run.artifact.provenance,
        "saved",
        Some("Preserve reference bounds across a candidate limit change"),
        storage::ComparisonGate::All,
    )
    .unwrap();
    let workload = directory.path().join("workload.py");
    let text = fs::read_to_string(&workload).unwrap();
    fs::write(&workload, text.replace("else 1", "else 2")).unwrap();
    selection.targets[0].bounds[0].minimum = Some(2.0);
    options.baseline = Some("saved".into());
    assert!(!run_at(directory.path(), &selection, &options, &home).unwrap());
    let run: Run = storage::read(&home.join("runs/external-set.json")).unwrap();
    assert_eq!(run.samples[0].values, [2.0]);
    assert_eq!(run.samples[0].minimum_limit, Some(2.0));
    let reference = &run.reference.unwrap()[0];
    assert_eq!(reference.values, [1.0]);
    assert_eq!(reference.minimum_limit, Some(1.0));
}

#[test]
fn changing_case_between_repeats_with_same_metric_fails_the_run() {
    let (root, mut target) = setup();
    let storage_directory = tempfile::tempdir().unwrap();
    let home = crate::test_support::namespace(storage_directory.path());
    let state = storage_directory.path().join("repeat-marker");
    fs::write(
        root.path().join("workload.py"),
        format!(
            concat!(
                "import json, os\n",
                "flag = {:?}\n",
                "first = not os.path.exists(flag)\n",
                "if first:\n",
                "    open(flag, 'w').close()\n",
                "extra = 'external.work.a' if first else 'external.work.b'\n",
                "with open(os.environ['ACACIA_BENCH_OUTPUT'], 'a') as f:\n",
                "    f.write(json.dumps({{'case': 'external.work', 'metric': 'count', 'value': 1}}) + '\\n')\n",
                "    f.write(json.dumps({{'case': extra, 'metric': 'count', 'value': 1}}) + '\\n')\n",
            ),
            state
        ),
    )
    .unwrap();
    target.build = None;
    let selection = BenchmarkSelection {
        targets: vec![target],
        ..Default::default()
    };
    let options = BenchOptions::parse("run", vec!["external-set".into(), "--repeat=2".into()]).unwrap();
    assert!(run_at(root.path(), &selection, &options, &home).is_err());
    let run: Run = storage::read(&home.join("runs/external-set.json")).unwrap();
    assert!(
        run.samples[0]
            .failed
            .as_deref()
            .is_some_and(|reason| reason.contains("measurement identities or counts changed")),
        "{:?}",
        run.samples
    );
}

#[test]
fn pre_measurement_environment_difference_skips_reference_and_disqualifies_single_target() {
    let (root, mut target) = setup();
    target
        .tools
        .insert("python3".into(), vec!["-c".into(), "print(1)".into()]);
    let storage_directory = tempfile::tempdir().unwrap();
    let home = crate::test_support::namespace(storage_directory.path());
    let mut selection = BenchmarkSelection {
        targets: vec![target],
        ..Default::default()
    };
    let mut options = BenchOptions::parse("run", vec!["external-set".into(), "--repeat=1".into()]).unwrap();
    assert!(!run_at(root.path(), &selection, &options, &home).unwrap());
    let run: Run = storage::read(&home.join("runs/external-set.json")).unwrap();
    storage::compare_run(
        &home,
        "external-set",
        &run.artifact.provenance,
        "reviewed",
        Some("Pin tool fingerprint"),
        storage::ComparisonGate::All,
    )
    .unwrap();

    selection.targets[0]
        .tools
        .insert("python3".into(), vec!["-c".into(), "print(2)".into()]);
    options.baseline = Some("reviewed".into());
    assert!(run_at(root.path(), &selection, &options, &home).unwrap());
    let paired: Run = storage::read(&home.join("runs/external-set.json")).unwrap();
    assert!(paired.reference.unwrap().is_empty());
    let reason = paired.samples[0].inconclusive.as_deref().unwrap();
    assert!(reason.contains("tool.external.python3"), "{reason}");
}

#[path = "policy.rs"]
mod policy;
