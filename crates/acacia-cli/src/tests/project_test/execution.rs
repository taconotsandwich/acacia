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

#[test]
fn cancellation_before_start_is_delivered_when_the_run_id_arrives() {
    let cancellation = Cancellation::default();
    assert_eq!(cancellation.interrupt(), None);
    assert!(cancellation.started("run-a"));
    assert_eq!(cancellation.interrupt().as_deref(), Some("run-a"));
    cancellation.finished();
    assert_eq!(cancellation.interrupt(), None);
}

#[derive(clap::Parser)]
struct TestCli {
    #[command(subcommand)]
    action: super::super::TestAction,
}

fn run_args(project: &std::path::Path, format: &str) -> RunArgs {
    use clap::Parser;
    let cli = TestCli::try_parse_from([
        "acacia-test",
        "run",
        "--project",
        project.to_str().unwrap(),
        "--format",
        format,
    ])
    .unwrap();
    match cli.action {
        super::super::TestAction::Run(args) => args,
        _ => unreachable!(),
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
    for format in ["json", "jsonl"] {
        let cancellation = Cancellation::default();
        cancellation.interrupt();
        let mut bytes = Vec::new();
        let failure = run(&runner, &cancellation, run_args(project.path(), format), &mut bytes).unwrap_err();
        assert!(matches!(
            failure,
            CliError::ProjectTest(ref inner)
                if inner.kind == FailureKind::Canceled && inner.message.contains("compilation canceled")
        ));
        assert_eq!(cancellation.interrupt(), None);
        if format == "json" {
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
    let cancellation = Cancellation::default();
    let error = run(
        &runner,
        &cancellation,
        run_args(project.path(), "jsonl"),
        &mut BrokenPipe,
    )
    .unwrap_err();
    assert!(matches!(error, CliError::IO(error) if error.kind() == std::io::ErrorKind::BrokenPipe));
    assert_eq!(cancellation.interrupt(), None);
}

#[test]
fn interrupted_cli_list_reports_cancellation_without_starting_a_build() {
    use clap::Parser;
    let project = tempfile::tempdir().unwrap();
    let cli = TestCli::try_parse_from([
        "acacia-test",
        "list",
        "--project",
        project.path().to_str().unwrap(),
        "--format",
        "json",
    ])
    .unwrap();
    let super::super::TestAction::List(args) = cli.action else {
        unreachable!()
    };
    let runner = TestRunner::with_builder(|_, _, _| panic!("interrupted listing started a build"));
    let mut bytes = Vec::new();
    let error = list(&runner, Arc::new(AtomicBool::new(true)), args, &mut bytes).unwrap_err();
    assert!(matches!(
        error,
        CliError::ProjectTest(ref inner) if inner.kind == FailureKind::Canceled
    ));
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let failure: TestFailure = serde_json::from_value(value["error"].clone()).unwrap();
    assert_eq!(failure.kind, FailureKind::Canceled);
}
