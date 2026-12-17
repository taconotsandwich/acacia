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

fn recording_worker(path: &std::path::Path, discovered: &[TestDescriptor], marker: &str) {
    let frame = |id, response| {
        let json = serde_json::to_string(&WorkerResponseEnvelope { id: Some(id), response }).unwrap();
        format!(
            "printf '%s\\n' '{}'\n",
            json.replace(char::from(39), &format!("'{}''", char::from(92)))
        )
    };
    let stopped = |id| frame(id, WorkerResponse::Stopped(Ok(())));
    let discovered_frame = frame(
        1,
        WorkerResponse::Session(Ok(TestSessionResponse::Discovered {
            tests: discovered.to_vec(),
        })),
    );
    let mut case_branches = String::new();
    for case in discovered {
        let progress_start = frame(
            1,
            WorkerResponse::Session(Ok(TestSessionResponse::Progress {
                state: TestProgress {
                    status: TestStatus::Running,
                    frames: 0,
                    fixed_ticks: 0,
                    failures: vec![],
                    commands: vec![],
                    logs: vec![],
                },
            })),
        );
        let progress_done = frame(
            2,
            WorkerResponse::Session(Ok(TestSessionResponse::Progress {
                state: TestProgress {
                    status: TestStatus::Passed,
                    frames: 1,
                    fixed_ticks: 0,
                    failures: vec![],
                    commands: vec![],
                    logs: vec![],
                },
            })),
        );
        let finished = frame(
            3,
            WorkerResponse::Session(Ok(TestSessionResponse::Finished {
                result: Box::new(TestResult {
                    descriptor: case.clone(),
                    status: TestStatus::Passed,
                    frames: 1,
                    fixed_ticks: 0,
                    elapsed_ms: 1,
                    failures: vec![],
                    observations: vec![acacia_test::Observation {
                        frame: 1,
                        fixed_tick: 0,
                        name: "worker_kind".into(),
                        value: serde_json::json!(marker),
                    }],
                    artifacts: vec![],
                    logs: vec![],
                }),
            })),
        );
        case_branches.push_str(&format!(
            concat!(
                "*'\"id\":\"{}\"'*)\n",
                "{}read -r request\n",
                "{}read -r request\n",
                "{}read -r request\n",
                "{}exit 0;;\n",
            ),
            case.id,
            progress_start,
            progress_done,
            finished,
            stopped(4),
        ));
    }
    let script = format!(
        concat!(
            "#!/bin/sh\nread -r request\ncase \"$request\" in\n",
            "*'\"op\":\"discover\"'*)\n{}read -r request\n{}exit 0;;\n",
            "{}*) exit 11;;\nesac\n",
        ),
        discovered_frame,
        stopped(2),
        case_branches,
    );
    acacia_process_supervisor::write_executable(path, script.as_bytes()).expect("write the executable");
}

#[test]
fn editor_test_image_is_built_lazily_once_and_only_when_an_editor_case_is_selected() {
    let project = tempfile::tempdir().unwrap();
    let app_case = descriptor();
    let mut editor_one = descriptor();
    editor_one.id = "rust:game::EditorOne".into();
    editor_one.name = "EditorOne".into();
    editor_one.options.host = acacia_test::TestHost::Editor;
    let mut editor_two = descriptor();
    editor_two.id = "rust:game::EditorTwo".into();
    editor_two.name = "EditorTwo".into();
    editor_two.options.host = acacia_test::TestHost::Editor;
    let all = vec![app_case.clone(), editor_one.clone(), editor_two.clone()];

    let app_worker = project.path().join("app-worker");
    let editor_worker = project.path().join("editor-worker");
    recording_worker(&app_worker, &all, "app");
    recording_worker(&editor_worker, &all, "editor");

    let builds = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let recorded = std::sync::Arc::clone(&builds);
    let app_bin = app_worker.clone();
    let editor_bin = editor_worker.clone();
    let runner = crate::TestRunner::with_builder(move |_, request, _| {
        recorded.lock().unwrap().push(request.host);
        let binary = match request.host {
            acacia_test::TestHost::App => app_bin.clone(),
            acacia_test::TestHost::Editor => editor_bin.clone(),
            acacia_test::TestHost::Player => panic!("unexpected Player build"),
        };
        Ok(crate::TestImage::native(binary))
    });

    // Discovery never builds the Editor image even when Editor cases exist.
    let discovered = runner.discover(project.path(), Default::default()).unwrap();
    assert_eq!(discovered.len(), 3);
    assert_eq!(*builds.lock().unwrap(), vec![acacia_test::TestHost::App]);

    // Selecting only App cases never builds the Editor image.
    builds.lock().unwrap().clear();
    let mut app_only = TestRunRequest::new(project.path());
    app_only.ids.push(app_case.id.clone());
    let report = runner.run(&app_only, |_| {}).unwrap();
    assert!(report.passed(), "{report:?}");
    assert_eq!(*builds.lock().unwrap(), vec![acacia_test::TestHost::App]);
    assert_eq!(report.results[0].observations[0].value, serde_json::json!("app"));

    // A mixed run builds App once (for discovery + App cases) and Editor once
    // (reused across every selected Editor case), routing each host to its image.
    builds.lock().unwrap().clear();
    let report = runner.run(&TestRunRequest::new(project.path()), |_| {}).unwrap();
    assert!(report.passed(), "{report:?}");
    assert_eq!(
        *builds.lock().unwrap(),
        vec![acacia_test::TestHost::App, acacia_test::TestHost::Editor]
    );
    let worker_of = |id: &str| {
        report
            .results
            .iter()
            .find(|result| result.descriptor.id == id)
            .unwrap()
            .observations[0]
            .value
            .clone()
    };
    assert_eq!(worker_of(&app_case.id), serde_json::json!("app"));
    assert_eq!(worker_of(&editor_one.id), serde_json::json!("editor"));
    assert_eq!(worker_of(&editor_two.id), serde_json::json!("editor"));
}
