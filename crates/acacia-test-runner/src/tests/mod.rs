use crate::TestRunRequest;
use crate::{TestRunReport, write_json, write_junit};
use acacia_test::{FailureKind, TestFailure, TestResult, TestStatus};
use acacia_test::{SourceLocation, TestDescriptor, TestLanguage, TestOptions};

pub(super) fn descriptor() -> TestDescriptor {
    TestDescriptor {
        id: "movement::jump[fast]".into(),
        name: "Jump fast".into(),
        language: TestLanguage::Rust,
        source: SourceLocation {
            file: "tests/jump.rs".into(),
            line: 12,
        },
        options: TestOptions {
            tags: vec!["smoke".into(), "physics".into()],
            ..Default::default()
        },
        covers: vec!["game.jump".into()],
        parameters: vec![],
    }
}

/// Writes `contents` to the executable `path` from a child process. Had this
/// process opened the file for writing, a child another case forks meanwhile
/// would keep that descriptor until it execs, and running the file in that
/// window fails with "Text file busy" (ETXTBSY).
#[cfg(unix)]
pub(crate) fn write_executable(path: &std::path::Path, contents: &str) {
    use std::{
        io::Write,
        os::unix::fs::PermissionsExt,
        process::{Command, Stdio},
    };

    let mut writer = Command::new("tee")
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    // The handle drops at the end of the statement, closing tee's input.
    writer
        .stdin
        .take()
        .unwrap()
        .write_all(contents.as_bytes())
        .unwrap();
    assert!(writer.wait().unwrap().success(), "tee {}", path.display());
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn selection_combines_identity_substring_and_all_requested_tags() {
    let test = descriptor();
    let mut request = TestRunRequest::new(".");
    assert!(request.matches(&test));
    request.filter = Some("Jump".into());
    request.tags = vec!["smoke".into(), "physics".into()];
    request.ids = vec![test.id.clone()];
    assert!(request.matches(&test));
    request.tags.push("missing".into());
    assert!(!request.matches(&test));
    request.tags.pop();
    request.ids = vec!["different".into()];
    assert!(!request.matches(&test));
}

#[test]
fn platform_and_runtime_selection_survive_serialization_without_changing_case_selection() {
    let test = descriptor();
    let request: TestRunRequest = serde_json::from_value(serde_json::json!({
        "project":"game", "target":"ios-simulator", "runtime":"nativeaot",
        "host":"player", "ids":[test.id], "update_baselines":true
    }))
    .unwrap();
    assert!(request.matches(&test));
    assert_eq!(request.target, crate::TestTarget::IosSimulator);
    assert_eq!(request.runtime, crate::TestRuntime::Nativeaot);
    assert_eq!(request.host, Some(acacia_test::TestHost::Player));
    let encoded = serde_json::to_value(&request).unwrap();
    assert_eq!(encoded["target"], "ios-simulator");
    assert_eq!(encoded["update_baselines"], true);
    assert!("ios-device".parse::<crate::TestTarget>().is_err());
    assert!("mono".parse::<crate::TestRuntime>().is_err());
}
#[test]
fn reports_retain_failed_status_failure_details_and_xml_safe_text() {
    let directory = tempfile::tempdir().unwrap();
    let mut failure = TestFailure::assertion("expected <ready> & \"visible\"\0");
    failure.frame = Some(4);
    failure.expected = Some(Box::new(serde_json::json!("ready")));
    failure.actual = Some(Box::new(serde_json::json!("loading")));
    let result = TestResult {
        descriptor: descriptor(),
        status: TestStatus::Failed,
        frames: 4,
        fixed_ticks: 2,
        elapsed_ms: 125,
        failures: vec![failure],
        observations: vec![],
        artifacts: vec![],
        logs: vec![],
    };
    let mut report = TestRunReport {
        run_id: "run".into(),
        discovered: 3,
        results: vec![result],
        artifact_root: directory.path().to_owned(),
        contract_coverage: None,
    };
    let json = directory.path().join("result.json");
    write_json(&report, &json).unwrap();
    let decoded: TestRunReport = serde_json::from_slice(&std::fs::read(json).unwrap()).unwrap();
    assert_eq!(decoded.results[0].failures[0].kind, FailureKind::Assertion);
    assert_eq!(decoded.results[0].failures[0].frame, Some(4));
    assert!(!decoded.passed());
    assert_eq!(decoded.status(), TestStatus::Failed);
    let junit = directory.path().join("junit.xml");
    write_junit(&report, &junit).unwrap();
    let xml = std::fs::read_to_string(&junit).unwrap();
    assert!(xml.contains("&lt;ready&gt; &amp; &quot;visible&quot;"));
    assert!(!xml.contains('\0'));
    assert!(xml.contains("time=\"0.125\""));
    report.results[0].failures.clear();
    write_junit(&report, &junit).unwrap();
    assert!(std::fs::read_to_string(junit).unwrap().contains("<failure"));
    report.results.clear();
    assert!(!report.passed());
    assert_eq!(report.status(), TestStatus::Failed);
}

#[test]
fn cancellation_cannot_hide_failure_details_behind_inconsistent_worker_status() {
    let result = TestResult {
        descriptor: descriptor(),
        status: TestStatus::Canceled,
        frames: 0,
        fixed_ticks: 0,
        elapsed_ms: 0,
        failures: vec![TestFailure::new(FailureKind::Teardown, "cleanup failed")],
        observations: vec![],
        artifacts: vec![],
        logs: vec![],
    };
    let mut report = TestRunReport {
        run_id: "run".into(),
        discovered: 2,
        results: vec![result.clone()],
        artifact_root: ".".into(),
        contract_coverage: None,
    };
    assert_eq!(report.status(), TestStatus::Failed);
    report.results[0].failures.clear();
    report.results.push(TestResult {
        status: TestStatus::Passed,
        ..result
    });
    assert_eq!(report.status(), TestStatus::Failed);
}

#[test]
fn cancellation_preserves_failed_cases_in_the_aggregate_status() {
    let result = TestResult {
        descriptor: descriptor(),
        status: TestStatus::Canceled,
        frames: 0,
        fixed_ticks: 0,
        elapsed_ms: 0,
        failures: vec![],
        observations: vec![],
        artifacts: vec![],
        logs: vec![],
    };
    let mut report = TestRunReport {
        run_id: "run".into(),
        discovered: 2,
        results: vec![result.clone()],
        artifact_root: ".".into(),
        contract_coverage: None,
    };
    assert_eq!(report.status(), TestStatus::Canceled);
    report.results.push(TestResult {
        status: TestStatus::Failed,
        ..result
    });
    assert_eq!(report.status(), TestStatus::Failed);
}

#[test]
fn cancel_all_reaches_discovery_build_and_releases_registration_after_cleanup() {
    use std::sync::{Arc, Mutex, atomic::Ordering, mpsc};
    use std::time::Duration;

    let project = tempfile::tempdir().unwrap();
    let (started, ready) = mpsc::sync_channel(1);
    let (release, released) = mpsc::sync_channel(1);
    let released = Mutex::new(released);
    let runner = Arc::new(crate::TestRunner::with_builder(move |_, _, canceled| {
        started.send(Arc::clone(canceled)).unwrap();
        released
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        assert!(canceled.load(Ordering::Acquire));
        Err(TestFailure::new(FailureKind::Canceled, "build canceled"))
    }));
    let discovery = {
        let runner = Arc::clone(&runner);
        std::thread::spawn(move || runner.discover(project.path(), Default::default()))
    };
    let canceled = ready.recv_timeout(Duration::from_secs(5)).unwrap();
    runner.cancel_all();
    release.send(()).unwrap();
    assert_eq!(
        discovery.join().unwrap().unwrap_err().kind,
        FailureKind::Canceled
    );

    canceled.store(false, Ordering::Release);
    runner.cancel_all();
    assert!(!canceled.load(Ordering::Acquire));
}

#[cfg(unix)]
mod discovery;

#[cfg(unix)]
mod execution;

#[cfg(unix)]
mod build_budget;

#[cfg(unix)]
mod image_case;
