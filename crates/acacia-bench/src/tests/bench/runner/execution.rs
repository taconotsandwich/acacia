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
    };
    let options =
        BenchOptions::parse("run", vec!["external-set".into(), "--repeat=1".into()]).unwrap();
    assert!(!run_at(directory.path(), &selection, &options, home.path()).unwrap());
    let key = format!(
        "{}-external-set",
        super::super::super::provenance::workspace_key(directory.path())
    );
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
    };
    let options =
        BenchOptions::parse("run", vec!["external-set".into(), "--repeat=1".into()]).unwrap();
    assert!(run_at(directory.path(), &selection, &options, home.path()).unwrap());
    let key = format!(
        "{}-external-set",
        super::super::super::provenance::workspace_key(directory.path())
    );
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
