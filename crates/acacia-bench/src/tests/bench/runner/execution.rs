use super::*;
use std::{fs, process::Command};

fn setup() -> (tempfile::TempDir, BenchmarkTarget) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    assert!(
        Command::new("git")
            .args(["init", "--quiet"])
            .arg(root)
            .status()
            .unwrap()
            .success()
    );
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/command-workload.py");
    fs::copy(fixture, root.join("workload.py")).unwrap();
    let target = toml::from_str(
        r#"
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
    .unwrap();
    (directory, target)
}

#[test]
fn fresh_run_builds_and_a_failed_build_preserves_the_latest_result() {
    let (directory, target) = setup();
    let home = tempfile::tempdir().unwrap();
    let mut selection = BenchmarkSelection {
        targets: vec![target],
        samples: vec![],
        ..Default::default()
    };
    let options =
        BenchOptions::parse("run", vec!["external-set".into(), "--repeat=1".into()]).unwrap();
    assert!(!run_at(directory.path(), &selection, &options, home.path()).unwrap());
    let key = "external-set";
    let path = home.path().join("runs").join(format!("{key}.json"));
    let previous = fs::read(&path).unwrap();
    let run: Run = storage::read(&path).unwrap();
    assert_eq!(run.samples[0].values, [1.0]);
    selection.targets[0].build = Some(vec!["missing-build-command".into()]);
    assert!(run_at(directory.path(), &selection, &options, home.path()).is_err());
    assert_eq!(fs::read(&path).unwrap(), previous);
}

#[test]
fn single_sample_absolute_failure_is_published_and_fails_the_run() {
    let (directory, mut target) = setup();
    let home = tempfile::tempdir().unwrap();
    target
        .bounds
        .push(super::super::super::registry::MetricBounds {
            case: "external.work".into(),
            metric: Metric::Count,
            minimum: None,
            maximum: Some(0.0),
        });
    let selection = BenchmarkSelection {
        targets: vec![target],
        samples: vec![],
        ..Default::default()
    };
    let options =
        BenchOptions::parse("run", vec!["external-set".into(), "--repeat=1".into()]).unwrap();
    assert!(
        run_at(directory.path(), &selection, &options, home.path())
            .unwrap_err()
            .contains("absolute limit")
    );
    assert_eq!(
        fs::read_dir(home.path().join("history")).unwrap().count(),
        1
    );
}

#[cfg(not(target_os = "macos"))]
#[test]
fn unavailable_targets_do_not_prevent_other_results_from_being_published() {
    let (directory, target) = setup();
    let home = tempfile::tempdir().unwrap();
    let mut unavailable = target.clone();
    unavailable.id = "mac-only".into();
    unavailable.cases = vec!["mac.work".into()];
    unavailable.capabilities = vec!["macos".into()];
    let selection = BenchmarkSelection {
        targets: vec![unavailable, target],
        samples: vec![],
        capabilities: BTreeMap::from([(
            "macos".into(),
            acacia_bench::registry::Capability {
                platforms: vec!["macos".into()],
                ..Default::default()
            },
        )]),
        ..Default::default()
    };
    let options =
        BenchOptions::parse("run", vec!["external-set".into(), "--repeat=1".into()]).unwrap();
    assert!(run_at(directory.path(), &selection, &options, home.path()).unwrap());
    let key = "external-set";
    let run: Run = storage::read(&home.path().join("runs").join(format!("{key}.json"))).unwrap();
    assert!(
        run.samples
            .iter()
            .any(|sample| sample.id == "external.work" && sample.values == [1.0])
    );
    assert!(run.samples.iter().any(|sample| {
        sample.id == "mac.work"
            && sample
                .inconclusive
                .as_ref()
                .unwrap()
                .contains("UNAVAILABLE macos")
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
        let home = tempfile::tempdir().unwrap();
        target.metric = Metric::Nanoseconds;
        target.cases = vec!["external.timed".into()];
        target.command.as_mut().unwrap()[2] = "timed".into();
        target.bounds = vec![super::super::super::registry::MetricBounds {
            case: target.cases[0].clone(),
            metric: Metric::Nanoseconds,
            minimum,
            maximum,
        }];
        let selection = BenchmarkSelection {
            targets: vec![target],
            ..Default::default()
        };
        let options =
            BenchOptions::parse("run", vec!["timed-set".into(), "--repeat=1".into()]).unwrap();
        let result = run_at(root.path(), &selection, &options, home.path());
        if fails {
            assert!(result.unwrap_err().contains("absolute limit"));
        } else {
            assert!(result.unwrap());
        }
        let key = "timed-set";
        let run: Run =
            storage::read(&home.path().join("runs").join(format!("{key}.json"))).unwrap();
        assert!(run.samples[0].values[0] > 0.0);
        assert!(run.samples[0].inconclusive.is_some());
    }
}

#[test]
fn reference_uses_its_own_prepared_directory() {
    let (root, target) = setup();
    let home = tempfile::tempdir().unwrap();
    fs::write(root.path().join("value.txt"), "1").unwrap();
    let selection = BenchmarkSelection {
        targets: vec![target],
        ..Default::default()
    };
    let mut options =
        BenchOptions::parse("run", vec!["paired".into(), "--repeat=1".into()]).unwrap();
    run_at(root.path(), &selection, &options, home.path()).unwrap();
    let key = "paired";
    storage::compare_run(
        home.path(),
        key,
        &super::super::super::provenance::source(root.path()).unwrap(),
        "reviewed",
        Some("Validate reference input isolation"),
        storage::ComparisonGate::All,
    )
    .unwrap();
    fs::write(root.path().join("value.txt"), "2").unwrap();
    options.baseline = Some("reviewed".into());
    run_at(root.path(), &selection, &options, home.path()).unwrap();
    let run: Run = storage::read(&home.path().join("runs").join(format!("{key}.json"))).unwrap();
    assert_eq!(run.samples[0].values, [2.0]);
    assert_eq!(run.reference.unwrap()[0].values, [1.0]);
}

#[test]
fn command_without_build_is_staged_and_mutation_does_not_change_prepared_inputs() {
    let (root, mut target) = setup();
    let home = tempfile::tempdir().unwrap();
    target.build = None;
    let selection = BenchmarkSelection {
        targets: vec![target],
        ..Default::default()
    };
    let options = BenchOptions::parse("run", vec!["no-build".into(), "--repeat=1".into()]).unwrap();
    assert!(!run_at(root.path(), &selection, &options, home.path()).unwrap());
    let run: Run = storage::read(&home.path().join("runs/no-build.json")).unwrap();
    let original = fs::read(
        run.artifact.programs[0]
            .working_directory
            .join("workload.py"),
    )
    .unwrap();
    let workspace =
        super::super::super::runner::workspace::Workspace::new(home.path(), "private").unwrap();
    let programs = workspace.prepare(home.path(), &run.artifact).unwrap();
    let script = programs[0].working_directory.join("workload.py");
    fs::write(&script, "mutated working input").unwrap();
    assert_eq!(
        fs::read(
            run.artifact.programs[0]
                .working_directory
                .join("workload.py")
        )
        .unwrap(),
        original
    );
    super::super::super::prepare::cache::verify_artifact(home.path(), &run.artifact).unwrap();
    drop(workspace);
    assert!(!home.path().join("workspaces/private").exists());
}

#[test]
fn a_warmup_limit_breach_cannot_be_discarded() {
    let (root, mut target) = setup();
    let home = tempfile::tempdir().unwrap();
    target.metric = Metric::Nanoseconds;
    target.cases = vec!["external.timed".into()];
    target.command.as_mut().unwrap()[2] = "timed-warmup-breach".into();
    target.bounds = vec![acacia_bench::registry::MetricBounds {
        case: target.cases[0].clone(),
        metric: Metric::Nanoseconds,
        minimum: Some(1e6),
        maximum: None,
    }];
    let selection = BenchmarkSelection {
        targets: vec![target],
        ..Default::default()
    };
    let options = BenchOptions::parse("run", vec!["warmup".into(), "--repeat=1".into()]).unwrap();
    assert!(
        run_at(root.path(), &selection, &options, home.path())
            .unwrap_err()
            .contains("absolute limit")
    );
    let run: Run = storage::read(&home.path().join("runs/warmup.json")).unwrap();
    assert_eq!(run.samples[0].values[0], 0.0);
    assert!(run.samples[0].values[1] >= 1e6);
}

#[cfg(unix)]
#[test]
fn executable_permission_changes_refresh_a_preparation_that_could_not_start() {
    use std::os::unix::fs::PermissionsExt;
    let (root, mut target) = setup();
    let home = tempfile::tempdir().unwrap();
    let script = root.path().join("workload.py");
    let text = fs::read_to_string(&script).unwrap();
    fs::write(&script, format!("#!/usr/bin/env python3\n{text}")).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o644)).unwrap();
    target.build = None;
    target.command = Some(vec!["{output}/workload.py".into(), "run".into()]);
    let selection = BenchmarkSelection {
        targets: vec![target],
        ..Default::default()
    };
    let options =
        BenchOptions::parse("run", vec!["permissions".into(), "--repeat=1".into()]).unwrap();
    assert!(run_at(root.path(), &selection, &options, home.path()).is_err());
    assert!(!home.path().join("runs/permissions.json").exists());
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!run_at(root.path(), &selection, &options, home.path()).unwrap());
    let run: Run = storage::read(&home.path().join("runs/permissions.json")).unwrap();
    assert_eq!(run.samples[0].values, [1.0]);
}
