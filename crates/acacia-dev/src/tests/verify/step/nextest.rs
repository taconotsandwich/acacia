use super::*;
use crate::cargo_target::CargoTestTarget;
use crate::verify::{
    evidence::{EvidencePolicy, LibtestSelection, LibtestSuite},
    report::StepOutcome,
};
use std::time::Duration;

#[test]
#[ignore = "requires pinned cargo-nextest and a working host Rust toolchain"]
fn native_nextest_executes_fresh_evidence_and_rejects_red_and_empty_runs() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    fs::create_dir(root.join("src")).unwrap();
    fs::create_dir(root.join(".config")).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/nextest.toml"),
        root.join(".config/nextest.toml"),
    )
    .unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[workspace]\n[package]\nname=\"nextest-fixture\"\nversion=\"0.1.0\"\nedition=\"2021\"\n",
    )
    .unwrap();
    fs::write(
        root.join("src/lib.rs"),
        r#"
        #[test] fn passes() {
            if let Some(path) = std::env::var_os("ACACIA_NEXTEST_HEARTBEAT") {
                use std::io::Write;
                let mut file = std::fs::File::create(path).unwrap();
                loop {
                    file.write_all(b"x").unwrap();
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
            assert!(std::env::var_os("ACACIA_NEXTEST_FAIL").is_none());
        }
        #[test] #[ignore] fn ignored() {}
    "#,
    )
    .unwrap();
    let step = Step::command(
        "fixture.nextest",
        "native nextest fixture",
        "cargo",
        vec!["nextest", "run", "-p", "nextest-fixture", "--lib"],
    )
    .with_evidence(EvidencePolicy::nextest(
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::new("nextest-fixture", CargoTestTarget::Lib)],
    ));
    let logs = root.join("logs");
    let config = StepRunConfig {
        index: 0,
        log_dir: Some(&logs),
        timeout: Duration::from_secs(120),
    };
    let passed = step.run(root, &config).unwrap();
    assert!(matches!(passed.outcome, StepOutcome::Passed), "{passed:?}");
    assert!(!step.cache_eligible());
    let timed_out = step
        .run(
            root,
            &StepRunConfig {
                timeout: Duration::from_nanos(1),
                ..config
            },
        )
        .unwrap();
    assert!(matches!(timed_out.outcome, StepOutcome::TimedOut(_)));
    let hung = step
        .clone()
        .with_workspace_env("ACACIA_NEXTEST_HEARTBEAT", "heartbeat")
        .run(
            root,
            &StepRunConfig {
                timeout: Duration::from_secs(2),
                ..config
            },
        )
        .unwrap();
    assert!(matches!(hung.outcome, StepOutcome::TimedOut(_)), "{hung:?}");
    let heartbeat = root.join("heartbeat");
    let stopped_at = fs::metadata(&heartbeat).unwrap().len();
    assert!(
        stopped_at > 0,
        "the test must have started before its deadline"
    );
    std::thread::sleep(Duration::from_millis(120));
    assert_eq!(
        fs::metadata(heartbeat).unwrap().len(),
        stopped_at,
        "a timed-out nextest child is still running"
    );
    let failed = step
        .clone()
        .with_env("ACACIA_NEXTEST_FAIL", "1")
        .run(root, &config)
        .unwrap();
    assert!(
        matches!(failed.outcome, StepOutcome::Failed(_)),
        "{failed:?}"
    );
    let mut empty = step;
    empty.args.push("absent_test_name");
    empty.evidence_policy = EvidencePolicy::nextest(
        LibtestSelection::new(Some("absent_test_name"), false, false),
        vec![LibtestSuite::new("nextest-fixture", CargoTestTarget::Lib)],
    );
    let empty = empty.run(root, &config).unwrap();
    assert!(matches!(empty.outcome, StepOutcome::Failed(_)), "{empty:?}");
    let directories = fs::read_dir(&logs)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir())
        .count();
    assert_eq!(
        directories, 4,
        "every invocation must own a fresh evidence directory"
    );
}

#[test]
#[ignore = "requires pinned cargo-nextest and workspace build dependencies"]
fn native_nextest_runs_repository_library_and_integration_steps() {
    let root = crate::workspace_root().unwrap();
    let logs = tempfile::tempdir().unwrap();
    let steps = crate::verify::fast_steps()
        .into_iter()
        .chain(crate::verify::tilemap_steps())
        .collect::<Vec<_>>();
    for id in ["fast.managed-source-tests", "tilemap.shader-parse"] {
        let step = steps
            .iter()
            .find(|step| step.id.as_str() == id)
            .expect("repository step must exist");
        let config = StepRunConfig {
            index: 0,
            log_dir: Some(logs.path()),
            timeout: Duration::from_secs(900),
        };
        let report = step.run(&root, &config).unwrap();
        assert!(matches!(report.outcome, StepOutcome::Passed), "{report:?}");
    }
}
