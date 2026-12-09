use super::*;
use acacia_test_host::evidence::observes_logs;

#[acacia_test]
#[derive(Default)]
struct PassingCase;
impl ScriptTest for PassingCase {
    fn resume(&mut self, cx: &mut ScriptCtx<'_>, test: &mut TestContext) -> Result<TestStep, TestFailure> {
        let node = test.fixture.node("TestRoot")?;
        if cx.resolve_node(node).is_none() {
            return Err(TestFailure::assertion("fixture node was not loaded"));
        }
        test.observe("body", test.frame())?;
        Ok(TestStep::Complete)
    }
    fn after_each(&mut self, _: &mut ScriptCtx<'_>, test: &mut TestContext) -> Result<(), TestFailure> {
        test.attach_text("cleanup.txt", "completed");
        Ok(())
    }
}

#[acacia_test]
#[derive(Default)]
struct WaitingCase;
impl ScriptTest for WaitingCase {
    fn resume(&mut self, _: &mut ScriptCtx<'_>, _: &mut TestContext) -> Result<TestStep, TestFailure> {
        Ok(TestStep::WaitFrames(10))
    }
    fn after_each(&mut self, _: &mut ScriptCtx<'_>, test: &mut TestContext) -> Result<(), TestFailure> {
        test.attach_text("cleanup.txt", "canceled");
        Ok(())
    }
}

pub(super) fn start(name: &str, max_frames: u64, packages: &[&str]) -> (tempfile::TempDir, RuntimePlayBackend) {
    let directory = tempfile::tempdir().unwrap();
    crate::test_support::write_test_manifest(directory.path(), packages, "");
    let descriptor = native::discover()
        .unwrap()
        .into_iter()
        .find(|test| test.name == name)
        .unwrap();
    let mut backend = RuntimePlayBackend::new(&[]);
    let response = backend
        .test_session(TestSessionRequest::Start {
            project_root: directory.path().to_owned(),
            id: descriptor.id,
            options: Box::new(TestOptions {
                max_frames,
                ..descriptor.options
            }),
            artifact_root: directory.path().join("results"),
            user_root: directory.path().join("user"),
            update_baselines: false,
            import_worker: None,
        })
        .unwrap();
    assert!(matches!(response, TestSessionResponse::Progress { .. }), "{response:?}");
    (directory, backend)
}

pub(super) fn finish(backend: &mut RuntimePlayBackend) -> TestResult {
    let TestSessionResponse::Finished { result } = backend
        .test_session(TestSessionRequest::Finish { cancel: false })
        .unwrap()
    else {
        panic!("missing result");
    };
    assert!(!backend.is_active());
    assert!(native::snapshot().is_none());
    *result
}

#[test]
fn actual_case_completes_with_fixture_observation_and_teardown_artifact() {
    let (directory, mut backend) = start("PassingCase", 10, &["acacia-script-rs"]);
    backend.test_session(TestSessionRequest::Advance).unwrap();
    assert_eq!(acacia_test_host::Host::clock(&backend), (1, 1));
    let result = finish(&mut backend);
    assert!(result.passed(), "{result:?}");
    assert_eq!(result.frames, 1);
    assert_eq!(result.observations[0].name, "body");
    assert_eq!(
        std::fs::read_to_string(directory.path().join("results/cleanup.txt")).unwrap(),
        "completed"
    );
}

#[test]
fn frame_timeout_retains_cleanup_and_does_not_leave_native_case_running() {
    let (directory, mut backend) = start("WaitingCase", 1, &["acacia-script-rs"]);
    backend.test_session(TestSessionRequest::Advance).unwrap();
    backend.test_session(TestSessionRequest::Advance).unwrap();
    let result = finish(&mut backend);
    assert_eq!(result.status, TestStatus::Failed);
    assert!(
        result
            .failures
            .iter()
            .any(|failure| failure.kind == FailureKind::Timeout)
    );
    assert_eq!(
        std::fs::read_to_string(directory.path().join("results/cleanup.txt")).unwrap(),
        "canceled"
    );
}

#[test]
fn shutdown_error_log_fails_an_otherwise_passing_case() {
    let (_directory, mut backend) = start("PassingCase", 10, &["acacia-script-rs"]);
    let shutdown_ran = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let marker = shutdown_ran.clone();
    {
        let app = &mut backend.session.as_mut().unwrap().app;
        assert!(observes_logs(&app.world));
        app.add_shutdown_hook("test-shutdown-log", move |world| {
            marker.store(true, std::sync::atomic::Ordering::Release);
            assert!(observes_logs(world));
            world
                .resource_mut::<acacia_app::console_plugin::LogStoreResource>()
                .0
                .push(acacia_console::LogEntry {
                    id: 0,
                    timestamp_ms: 0.0,
                    frame_number: 1,
                    level: acacia_console::LogLevel::Error,
                    category: "Test".into(),
                    message: "shutdown diagnostic".into(),
                    source: acacia_console::LogSource::Engine,
                    stack_trace: None,
                    context_entity: None,
                });
            Ok(())
        });
    }
    backend.test_session(TestSessionRequest::Advance).unwrap();
    let result = finish(&mut backend);
    assert!(
        shutdown_ran.load(std::sync::atomic::Ordering::Acquire),
        "shutdown hook was skipped"
    );
    assert_eq!(result.status, TestStatus::Failed);
    assert!(
        result
            .failures
            .iter()
            .any(|failure| failure.message.contains("shutdown diagnostic")),
        "{result:?}"
    );
}

#[test]
fn unsupported_capability_rejects_before_case_or_runtime_startup() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("acacia.toml"),
        "[engine.packages]\nenabled = [\"acacia-script-rs\"]\n",
    )
    .unwrap();
    let mut backend = RuntimePlayBackend::new(&[]);
    let response = backend
        .test_session(TestSessionRequest::Start {
            project_root: directory.path().to_owned(),
            id: "unused".into(),
            options: Box::new(TestOptions {
                requires: vec!["unavailable.target".into()],
                ..Default::default()
            }),
            artifact_root: directory.path().join("artifacts"),
            user_root: directory.path().join("user"),
            update_baselines: false,
            import_worker: None,
        })
        .unwrap();
    let TestSessionResponse::Rejected { failure } = response else {
        panic!("expected capability rejection");
    };
    assert_eq!(failure.kind, FailureKind::Capability);
    assert!(!backend.is_active());
    assert!(native::snapshot().is_none());
    assert!(!directory.path().join("artifacts").exists());
}

#[test]
fn failed_setup_clears_the_pending_native_case_before_a_later_start() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("acacia.toml"),
        "[engine.packages]\nenabled = [\"acacia-script-rs\"]\n",
    )
    .unwrap();
    let artifact_root = directory.path().join("occupied");
    std::fs::write(&artifact_root, "keep this file").unwrap();
    let descriptor = native::discover()
        .unwrap()
        .into_iter()
        .find(|test| test.name == "WaitingCase")
        .unwrap();
    let mut backend = RuntimePlayBackend::new(&[]);
    let response = backend
        .test_session(TestSessionRequest::Start {
            project_root: directory.path().to_owned(),
            id: descriptor.id,
            options: Box::new(descriptor.options),
            artifact_root: artifact_root.clone(),
            user_root: directory.path().join("user"),
            update_baselines: false,
            import_worker: None,
        })
        .unwrap();
    let TestSessionResponse::Rejected { failure } = response else {
        panic!("setup should reject the occupied artifact path");
    };
    assert_eq!(failure.kind, FailureKind::Setup);
    assert!(!backend.is_active());
    assert!(backend.test_session.is_none());
    assert!(native::snapshot().is_none());
    assert_eq!(std::fs::read_to_string(artifact_root).unwrap(), "keep this file");
    let (_next, mut next) = start("PassingCase", 10, &["acacia-script-rs"]);
    next.test_session(TestSessionRequest::Advance).unwrap();
    assert!(finish(&mut next).passed());
}

#[test]
fn a_second_start_preserves_the_active_case_and_its_cleanup() {
    let (directory, mut backend) = start("WaitingCase", 20, &["acacia-script-rs"]);
    let before = native::snapshot().unwrap();
    let error = backend
        .test_session(TestSessionRequest::Start {
            project_root: directory.path().to_owned(),
            id: "unrelated-case".into(),
            options: Box::default(),
            artifact_root: directory.path().join("unrelated-artifacts"),
            user_root: directory.path().join("unrelated-user"),
            update_baselines: false,
            import_worker: None,
        })
        .unwrap_err();
    assert!(error.message.contains("already active"), "{error:?}");
    assert!(backend.is_active());
    assert!(backend.test_session.is_some());
    assert_eq!(native::snapshot().unwrap().status, before.status);
    backend.test_session(TestSessionRequest::Advance).unwrap();
    backend.shutdown_test_worker().unwrap();
    assert!(native::snapshot().is_none());
    assert_eq!(
        std::fs::read_to_string(directory.path().join("results/cleanup.txt")).unwrap(),
        "canceled"
    );
    assert!(!directory.path().join("unrelated-artifacts").exists());
}

#[test]
fn dropping_an_active_case_completes_cleanup_before_releasing_its_world() {
    let (directory, mut backend) = start("WaitingCase", 20, &["acacia-script-rs"]);
    backend.test_session(TestSessionRequest::Advance).unwrap();
    drop(backend);
    assert!(native::snapshot().is_none());
    assert_eq!(
        std::fs::read_to_string(directory.path().join("results/cleanup.txt")).unwrap(),
        "canceled"
    );
    let (_next, mut next) = start("PassingCase", 10, &["acacia-script-rs"]);
    next.test_session(TestSessionRequest::Advance).unwrap();
    assert!(finish(&mut next).passed());
}

#[test]
fn missing_managed_host_rejects_csharp_capability_and_releases_the_started_app() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("acacia.toml"),
        "[engine.packages]\nenabled = [\"acacia-script-rs\"]\n",
    )
    .unwrap();
    let descriptor = native::discover()
        .unwrap()
        .into_iter()
        .find(|case| case.name == "PassingCase")
        .unwrap();
    let mut backend = RuntimePlayBackend::new(&[]);
    let response = backend
        .test_session(TestSessionRequest::Start {
            project_root: directory.path().to_owned(),
            id: descriptor.id,
            options: Box::new(TestOptions {
                requires: vec!["csharp".into()],
                ..descriptor.options
            }),
            artifact_root: directory.path().join("artifacts"),
            user_root: directory.path().join("user"),
            update_baselines: false,
            import_worker: None,
        })
        .unwrap();
    let TestSessionResponse::Rejected { failure } = response else {
        panic!("C# requires a loaded managed host");
    };
    assert_eq!(failure.kind, FailureKind::Capability);
    assert!(failure.message.contains("csharp"));
    assert!(!backend.is_active());
    assert!(backend.test_session.is_none());
    assert!(native::snapshot().is_none());
}
