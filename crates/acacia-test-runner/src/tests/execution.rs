use super::*;
use acacia_test::{TestEvent, TestLog, TestProgress, TestSessionResponse, WorkerResponse, WorkerResponseEnvelope};

#[test]
fn microphone_grants_require_an_explicit_mobile_device_before_building() {
    let project = tempfile::tempdir().unwrap();
    let runner = crate::TestRunner::with_builder(|_, _, _| panic!("must reject before build"));
    for (target, device) in [
        (crate::TestTarget::Native, Some("owned")),
        (crate::TestTarget::Web, Some("owned")),
        (crate::TestTarget::Android, None),
        (crate::TestTarget::IosSimulator, None),
    ] {
        let mut request = TestRunRequest::new(project.path());
        assert!(!request.grant_microphone);
        request.grant_microphone = true;
        request.target = target;
        request.device = device.map(str::to_owned);
        let failure = runner.run(&request, |_| {}).unwrap_err();
        assert_eq!(failure.kind, FailureKind::Capability);
        assert!(failure.message.contains("microphone grants"));
    }
}

fn fixture(exit: i32) -> (tempfile::TempDir, crate::TestRunner) {
    fixture_result(exit, descriptor(), TestStatus::Passed)
}

fn fixture_result(
    exit: i32,
    result_descriptor: TestDescriptor,
    status: TestStatus,
) -> (tempfile::TempDir, crate::TestRunner) {
    fixture_expecting(exit, result_descriptor, status, "")
}

/// A worker that refuses a start request lacking `start_fragment`.
fn fixture_expecting(
    exit: i32,
    result_descriptor: TestDescriptor,
    status: TestStatus,
    start_fragment: &str,
) -> (tempfile::TempDir, crate::TestRunner) {
    let adapter = serde_json::to_string(&result_descriptor.options.gpu_adapter).unwrap();
    let frame = |id, response| {
        let json = serde_json::to_string(&WorkerResponseEnvelope { id: Some(id), response }).unwrap();
        format!(
            "printf '%s\\n' '{}'\n",
            json.replace(char::from(39), &format!("'{}''", char::from(92)))
        )
    };
    let stopped = |id| frame(id, WorkerResponse::Stopped(Ok(())));
    let discovered = frame(
        1,
        WorkerResponse::Session(Ok(TestSessionResponse::Discovered {
            tests: vec![descriptor()],
        })),
    );
    let log = TestLog {
        frame: 1,
        level: "info".into(),
        message: "case advanced".into(),
    };
    let progress = |id, status, frames, logs| {
        frame(
            id,
            WorkerResponse::Session(Ok(TestSessionResponse::Progress {
                state: TestProgress {
                    status,
                    frames,
                    fixed_ticks: 0,
                    failures: vec![],
                    commands: vec![],
                    logs,
                },
            })),
        )
    };
    let finished = frame(
        3,
        WorkerResponse::Session(Ok(TestSessionResponse::Finished {
            result: Box::new(TestResult {
                descriptor: result_descriptor,
                status,
                frames: 1,
                fixed_ticks: 0,
                elapsed_ms: 1,
                failures: vec![],
                observations: vec![],
                artifacts: vec![],
                logs: vec![log.clone()],
            }),
        })),
    );
    discovery::script_worker(format!(
        "#!/bin/sh\nread -r request\ncase \"$request\" in *'\"op\":\"discover\"'*)\n{discovered}read -r request\n{}exit 0;;\nesac\ncase \"$request\" in *'\"gpu_adapter\":{adapter}'*) ;; *) exit 9;; esac\ncase \"$request\" in *'{start_fragment}'*) ;; *) exit 10;; esac\n{}read -r request\n{}read -r request\n{finished}read -r request\n{}exit {exit}\n",
        stopped(2),
        progress(1, TestStatus::Running, 0, vec![]),
        progress(2, TestStatus::Passed, 1, vec![log]),
        stopped(4),
    ))
}

#[test]
fn adapter_override_reaches_the_worker_request_and_case_report() {
    for adapter in [
        acacia_test::TestGpuAdapter::Hardware,
        acacia_test::TestGpuAdapter::Software,
    ] {
        let mut selected = descriptor();
        selected.options.gpu_adapter = Some(adapter);
        let (project, runner) = fixture_result(0, selected, TestStatus::Passed);
        let mut request = TestRunRequest::new(project.path());
        request.gpu_adapter = Some(adapter);
        let report = runner.run(&request, |_| {}).unwrap();
        assert!(report.passed(), "{report:?}");
        assert_eq!(report.results[0].descriptor.options.gpu_adapter, Some(adapter));
    }
}

#[test]
fn a_finished_reply_must_be_terminal_and_belong_to_the_selected_case() {
    let mut wrong = descriptor();
    wrong.id = "another-case".into();
    for (descriptor, status) in [(descriptor(), TestStatus::Running), (wrong, TestStatus::Passed)] {
        let (project, runner) = fixture_result(0, descriptor, status);
        let report = runner.run(&TestRunRequest::new(project.path()), |_| {}).unwrap();
        assert!(!report.passed());
        assert_eq!(report.results[0].failures[0].kind, FailureKind::Infrastructure);
    }
}

#[test]
fn run_streams_case_logs_and_retains_shutdown_failures_in_its_report() {
    for exit in [0, 7] {
        let (project, runner) = fixture(exit);
        let mut events = Vec::new();
        let report = runner
            .run(&TestRunRequest::new(project.path()), |event| events.push(event))
            .unwrap();
        assert_eq!(report.results.len(), 1);
        assert_eq!(report.results[0].frames, 1);
        assert_eq!(report.passed(), exit == 0);
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(event, TestEvent::Log { .. }))
                .count(),
            1
        );
        assert!(matches!(events.last(), Some(TestEvent::RunFinished { .. })));
        assert!(report.artifact_root.join("results.json").is_file());
        if exit != 0 {
            assert_eq!(report.results[0].failures[0].kind, FailureKind::Teardown);
        }
    }
}

#[test]
fn cancellation_after_selection_finishes_the_run_without_starting_a_case() {
    let (project, runner) = fixture(7);
    let mut run_id = String::new();
    let report = runner
        .run(&TestRunRequest::new(project.path()), |event| match event {
            TestEvent::RunStarted { run_id: id } => run_id = id,
            TestEvent::Started { .. } => {
                assert!(runner.cancel(&run_id));
            }
            _ => {}
        })
        .unwrap();
    assert_eq!(report.status(), TestStatus::Canceled);
    assert_eq!(report.results[0].frames, 0);
    assert!(!runner.cancel(&run_id));
}

#[test]
fn an_editor_case_start_names_the_installed_import_worker_and_other_cases_name_none() {
    use acacia_paths::install::{InstallLayout, Tool};
    let worker = InstallLayout::current().unwrap().tool(Tool::ImportWorker);
    let named = format!("\"import_worker\":\"{}\"", worker.display());
    for (host, fragment) in [
        (acacia_test::TestHost::Editor, named.as_str()),
        (acacia_test::TestHost::App, "\"import_worker\":null"),
    ] {
        let mut selected = descriptor();
        selected.options.host = host;
        let (project, runner) = fixture_expecting(0, selected, TestStatus::Passed, fragment);
        let mut request = TestRunRequest::new(project.path());
        request.host = Some(host);
        let report = runner.run(&request, |_| {}).unwrap();
        assert!(report.passed(), "{host:?}: {report:?}");
    }
}
