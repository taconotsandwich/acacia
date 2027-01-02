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

/// The shell line with which a script worker answers the request `id`.
pub(super) fn frame(id: u64, response: WorkerResponse) -> String {
    let json = serde_json::to_string(&WorkerResponseEnvelope { id: Some(id), response }).unwrap();
    format!(
        "printf '%s\\n' '{}'\n",
        json.replace(char::from(39), &format!("'{}''", char::from(92)))
    )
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
    let adapter = serde_json::to_string(&acacia_test::engine::test_gpu_adapter(&result_descriptor.options)).unwrap();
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
                measurements: vec![],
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
        selected.options = acacia_test::engine::with_test_gpu_adapter(selected.options, Some(adapter));
        let (project, runner) = fixture_result(0, selected, TestStatus::Passed);
        let mut request = TestRunRequest::new(project.path());
        request.gpu_adapter = Some(adapter);
        let report = runner.run(&request, |_| {}).unwrap();
        assert!(report.passed(), "{report:?}");
        assert_eq!(
            acacia_test::engine::test_gpu_adapter(&report.results[0].descriptor.options),
            Some(adapter)
        );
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

/// A worker at `path` that discovers `discovered` and passes each of them with
/// the observation `worker_kind` of `marker`.
pub(super) fn recording_worker(path: &std::path::Path, discovered: &[TestDescriptor], marker: &str) {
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
                    measurements: vec![],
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
            host => panic!("unexpected {host:?} build"),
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

/// A worker for one case with a time budget of `timeout` milliseconds, which runs `case` once the start request is in.
fn timed_worker(timeout: u32, case: &str) -> (tempfile::TempDir, crate::TestRunner) {
    let mut selected = descriptor();
    selected.options.timeout_milliseconds = timeout;
    let discovered = frame(
        1,
        WorkerResponse::Session(Ok(TestSessionResponse::Discovered { tests: vec![selected] })),
    );
    let stopped = frame(2, WorkerResponse::Stopped(Ok(())));
    discovery::script_worker(format!(
        "#!/bin/sh\nread -r request\ncase \"$request\" in *'\"op\":\"discover\"'*)\n\
         {discovered}read -r request\n{stopped}exit 0;;\nesac\n{case}"
    ))
}

pub(super) fn progress(id: u64, status: TestStatus, frames: u64, logs: Vec<TestLog>) -> String {
    frame(
        id,
        WorkerResponse::Session(Ok(TestSessionResponse::Progress {
            state: TestProgress {
                status,
                frames,
                fixed_ticks: frames / 2,
                failures: vec![],
                commands: vec![],
                logs,
            },
        })),
    )
}

#[test]
fn a_slow_start_leaves_a_case_its_whole_time_limit() {
    let finished = TestResult {
        descriptor: descriptor(),
        status: TestStatus::Passed,
        frames: 1,
        fixed_ticks: 0,
        elapsed_ms: 1,
        failures: vec![],
        observations: vec![],
        measurements: vec![],
        artifacts: vec![],
        logs: vec![],
    };
    let (project, runner) = timed_worker(
        200,
        &format!(
            "sleep 3\n{}read -r request\n{}read -r request\n{}read -r request\n{}",
            progress(1, TestStatus::Running, 0, vec![]),
            progress(2, TestStatus::Passed, 1, vec![]),
            frame(
                3,
                WorkerResponse::Session(Ok(TestSessionResponse::Finished {
                    result: Box::new(finished)
                }))
            ),
            frame(4, WorkerResponse::Stopped(Ok(()))),
        ),
    );
    let report = runner.run(&TestRunRequest::new(project.path()), |_| {}).unwrap();
    assert!(report.passed(), "{report:?}");
}

#[test]
fn a_case_that_stops_answering_reports_its_last_frame_and_the_logs_so_far() {
    let log = TestLog {
        frame: 7,
        level: "info".into(),
        message: "door opened".into(),
    };
    let (project, runner) = timed_worker(
        200,
        &format!(
            "{}read -r request\n{}read -r request\nsleep 30\n",
            progress(1, TestStatus::Running, 0, vec![]),
            progress(2, TestStatus::Running, 7, vec![log.clone()]),
        ),
    );
    let report = runner.run(&TestRunRequest::new(project.path()), |_| {}).unwrap();
    let result = &report.results[0];
    let failure = &result.failures[0];
    assert_eq!(failure.kind, FailureKind::Timeout, "{result:?}");
    assert!(
        failure.message.starts_with("running the test took longer than 200ms: "),
        "{failure}"
    );
    assert_eq!((failure.frame, failure.fixed_tick), (Some(7), Some(3)));
    assert_eq!(failure.source.as_ref(), Some(&descriptor().source));
    assert_eq!(result.logs, [log]);
}

#[test]
fn a_worker_that_dies_while_it_loads_the_project_says_so() {
    let (project, runner) = timed_worker(30_000, "exit 9\n");
    let report = runner.run(&TestRunRequest::new(project.path()), |_| {}).unwrap();
    let failure = &report.results[0].failures[0];
    assert_eq!(failure.kind, FailureKind::Infrastructure, "{failure}");
    assert!(
        failure
            .message
            .starts_with("loading the project and starting the test failed: "),
        "{failure}"
    );
}

#[test]
fn a_run_keeps_its_results_and_reports_where_the_testing_settings_say() {
    let (project, runner) = fixture(0);
    let settings = project.path().join("settings/project");
    std::fs::create_dir_all(&settings).unwrap();
    std::fs::write(
        settings.join("testing.acaciadata"),
        "artifact_root = \"out/runs\"\njson_report = \"ci/results.json\"\njunit_report = \"ci/junit/results.xml\"\n",
    )
    .unwrap();
    let report = runner.run(&TestRunRequest::new(project.path()), |_| {}).unwrap();
    let project = project.path().canonicalize().unwrap();
    assert_eq!(report.artifact_root, project.join("out/runs").join(&report.run_id));
    assert!(report.artifact_root.join("results.json").is_file());
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(project.join("ci/results.json")).unwrap()).unwrap();
    assert_eq!(saved["run_id"], report.run_id.as_str());
    let junit = std::fs::read_to_string(project.join("ci/junit/results.xml")).unwrap();
    assert!(junit.contains("<testsuite"), "{junit}");
    assert!(!project.join("caches").exists());
}

#[test]
fn a_testing_setting_outside_the_project_fails_the_run_before_it_builds() {
    let project = tempfile::tempdir().unwrap();
    let settings = project.path().join("settings/project");
    std::fs::create_dir_all(&settings).unwrap();
    std::fs::write(
        settings.join("testing.acaciadata"),
        "json_report = \"../results.json\"\n",
    )
    .unwrap();
    let runner = crate::TestRunner::with_builder(|_, _, _| panic!("a refused setting must fail before build"));
    let failure = runner.run(&TestRunRequest::new(project.path()), |_| {}).unwrap_err();
    assert_eq!(failure.kind, FailureKind::Setup);
    assert!(
        failure.message.contains("invalid value for 'json_report'"),
        "{}",
        failure.message
    );
    assert!(!project.path().join("caches").exists());
    assert!(!project.path().parent().unwrap().join("results.json").exists());
}
