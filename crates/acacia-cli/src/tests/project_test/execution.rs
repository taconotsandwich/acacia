use super::*;
use acacia_test::{SourceLocation, TestLanguage, TestOptions};

fn descriptor(id: &str, tags: &[&str]) -> TestDescriptor {
    TestDescriptor {
        id: id.to_owned(),
        name: "player movement".to_owned(),
        language: TestLanguage::Rust,
        source: SourceLocation {
            file: "tests/movement.rs".to_owned(),
            line: 12,
        },
        options: TestOptions {
            tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
            ..TestOptions::default()
        },
        covers: Vec::new(),
        parameters: Vec::new(),
    }
}

#[test]
fn discovery_selection_combines_shared_filters_and_rejects_unknown_ids() {
    let tests = vec![
        descriptor("movement::walk", &["input", "smoke"]),
        descriptor("movement::run", &["input"]),
        descriptor("camera::pan", &["smoke"]),
    ];
    let mut request = TestRunRequest::new(".");
    request.filter = Some("movement".to_owned());
    request.tags = vec!["input".to_owned(), "smoke".to_owned()];
    let selected = select_tests(&request, tests.clone()).unwrap();
    assert_eq!(selected, vec![tests[0].clone()]);
    request.ids = vec!["movement::run".to_owned()];
    let failure = select_tests(&request, tests).unwrap_err();
    assert_eq!(failure.kind, FailureKind::Setup);
    assert!(failure.message.contains("movement::run"));
}

fn call(project: &std::path::Path, cancelled: bool) -> RouteCall<'_> {
    RouteCall {
        project: Some(project),
        arguments: serde_json::json!({}),
        cancellation: Arc::new(AtomicBool::new(cancelled)),
    }
}

#[test]
fn interrupted_cli_run_emits_one_terminal_failure_without_losing_cancellation() {
    use std::sync::atomic::Ordering;
    let project = tempfile::tempdir().unwrap();
    let runner = TestRunner::with_builder(|_, _, canceled| {
        assert!(canceled.load(Ordering::Acquire));
        Err(TestFailure::new(FailureKind::Canceled, "compilation canceled"))
    });
    for format in [OutputFormat::Json, OutputFormat::Jsonl] {
        let mut bytes = Vec::new();
        let failure = run(
            &runner,
            &call(project.path(), true),
            &TestRunRequest::new(project.path()),
            format,
            &mut bytes,
        )
        .unwrap_err();
        assert!(matches!(
            failure,
            CliError::ProjectTest(ref inner)
                if inner.kind == FailureKind::Canceled && inner.message.contains("compilation canceled")
        ));
        if format == OutputFormat::Json {
            let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            let failure: TestFailure = serde_json::from_value(value["error"].clone()).unwrap();
            assert_eq!(failure.kind, FailureKind::Canceled);
        } else {
            let events = String::from_utf8(bytes)
                .unwrap()
                .lines()
                .map(|line| serde_json::from_str::<TestEvent>(line).unwrap())
                .collect::<Vec<_>>();
            assert_eq!(events.len(), 2);
            assert!(matches!(events[0], TestEvent::RunStarted { .. }));
            assert!(matches!(events[1], TestEvent::RunFailed { .. }));
        }
    }
}

#[test]
fn a_cancellation_that_arrives_during_a_run_cancels_its_build() {
    use std::sync::atomic::Ordering;
    let project = tempfile::tempdir().unwrap();
    let call = call(project.path(), false);
    let flag = Arc::clone(&call.cancellation);
    let runner = TestRunner::with_builder(move |_, _, canceled| {
        flag.store(true, Ordering::Release);
        while !canceled.load(Ordering::Acquire) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Err(TestFailure::new(FailureKind::Canceled, "compilation canceled"))
    });
    let mut bytes = Vec::new();
    let failure = run(
        &runner,
        &call,
        &TestRunRequest::new(project.path()),
        OutputFormat::Jsonl,
        &mut bytes,
    )
    .unwrap_err();
    assert!(matches!(failure, CliError::ProjectTest(ref inner) if inner.kind == FailureKind::Canceled));
}

#[test]
fn a_broken_output_pipe_cancels_work_and_releases_the_active_run() {
    struct BrokenPipe;
    impl Write for BrokenPipe {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let project = tempfile::tempdir().unwrap();
    let runner = TestRunner::with_builder(|_, _, canceled| {
        assert!(canceled.load(std::sync::atomic::Ordering::Acquire));
        Err(TestFailure::new(FailureKind::Canceled, "output closed"))
    });
    let error = run(
        &runner,
        &call(project.path(), false),
        &TestRunRequest::new(project.path()),
        OutputFormat::Jsonl,
        &mut BrokenPipe,
    )
    .unwrap_err();
    assert!(matches!(error, CliError::IO(error) if error.kind() == std::io::ErrorKind::BrokenPipe));
}

#[test]
fn interrupted_cli_list_reports_cancellation_without_starting_a_build() {
    let project = tempfile::tempdir().unwrap();
    let runner = TestRunner::with_builder(|_, _, _| panic!("interrupted listing started a build"));
    let mut bytes = Vec::new();
    let error = list(
        &runner,
        Arc::new(AtomicBool::new(true)),
        &TestRunRequest::new(project.path()),
        OutputFormat::Json,
        &mut bytes,
    )
    .unwrap_err();
    assert!(matches!(
        error,
        CliError::ProjectTest(ref inner) if inner.kind == FailureKind::Canceled
    ));
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let failure: TestFailure = serde_json::from_value(value["error"].clone()).unwrap();
    assert_eq!(failure.kind, FailureKind::Canceled);
}

#[test]
fn a_testing_setting_outside_the_project_fails_the_run_before_it_builds() {
    let project = tempfile::tempdir().unwrap();
    let settings = project.path().join("settings/project");
    std::fs::create_dir_all(&settings).unwrap();
    std::fs::write(
        settings.join("testing.acaciadata"),
        "junit_report = \"/tmp/results.xml\"\n",
    )
    .unwrap();
    let runner = TestRunner::with_builder(|_, _, _| panic!("a refused setting must fail before build"));
    let mut bytes = Vec::new();
    let error = run(
        &runner,
        &call(project.path(), false),
        &TestRunRequest::new(project.path()),
        OutputFormat::Json,
        &mut bytes,
    )
    .unwrap_err();
    assert!(
        matches!(
            error,
            CliError::ProjectTest(ref inner)
                if inner.kind == FailureKind::Setup && inner.message.contains("invalid value for 'junit_report'")
        ),
        "{error}"
    );
    assert!(!project.path().join("caches").exists());
}
