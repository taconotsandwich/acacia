use super::*;
use acacia_test::{SourceLocation, TestCommand, TestOptions};

#[derive(Default)]
struct Backend {
    frame: u64,
    shutdowns: u32,
    cancel_frame: Option<u64>,
    cleanup_frames: u64,
    fail_shutdown: bool,
    complete_body: bool,
    capture: Option<image::RgbaImage>,
    capture_polls: u32,
    queue_gameplay_input: bool,
    /// What the next poll answers with, beside its status.
    poll_commands: Vec<TestCommand>,
    /// Each request about the games beside the test, with the frame it came in.
    instance_requests: Vec<(u64, serde_json::Value)>,
}

impl Host for Backend {
    fn capture_frame(&mut self) -> crate::CaptureFuture<'_> {
        Box::pin(std::future::poll_fn(move |cx| {
            self.capture_polls += 1;
            if self.capture_polls % 2 == 1 {
                cx.waker().wake_by_ref();
                return std::task::Poll::Pending;
            }
            std::task::Poll::Ready(
                self.capture
                    .take()
                    .ok_or_else(|| TestFailure::new(FailureKind::Capability, "fixture has no rendering")),
            )
        }))
    }
    fn execute_ui(
        &mut self,
        _: &std::collections::BTreeMap<String, acacia_script_host::reference::NodeId>,
        _: &acacia_test::UITestTarget,
        _: acacia_test::UITestAction,
    ) -> Result<(), acacia_test::TestFailure> {
        Err(acacia_test::TestFailure::new(
            acacia_test::FailureKind::Capability,
            "fixture has no UI",
        ))
    }
    fn queue_input(&mut self, _: &TestCommand) -> Result<(), acacia_test::TestFailure> {
        Err(acacia_test::TestFailure::new(
            acacia_test::FailureKind::Capability,
            "fixture has no input",
        ))
    }
    fn step(&mut self) -> Result<(), crate::HostError> {
        self.frame += 1;
        Ok(())
    }
    fn clock(&self) -> (u64, u64) {
        (self.frame, self.frame / 2)
    }
    fn is_active(&self) -> bool {
        self.shutdowns == 0
    }
    fn capture_logs(&mut self) {}
    fn shutdown(&mut self) -> Result<(), crate::HostError> {
        self.shutdowns += 1;
        if self.fail_shutdown {
            Err(crate::HostError::backend(std::io::Error::other("shutdown failed")))
        } else {
            Ok(())
        }
    }
    fn dispatch_managed(&mut self, request: serde_json::Value) -> Result<String, crate::HostError> {
        if request["op"] == "cancel" {
            self.cancel_frame = Some(self.frame);
        }
        let done = self
            .cancel_frame
            .map_or(self.complete_body, |frame| self.frame - frame >= self.cleanup_frames);
        let commands = if self.queue_gameplay_input {
            vec![TestCommand::ReleaseAll]
        } else if request["op"] == "instances" {
            self.instance_requests.push((self.frame, request["events"].clone()));
            vec![TestCommand::StopInstance { name: "client".into() }]
        } else if request["op"] == "poll" {
            std::mem::take(&mut self.poll_commands)
        } else {
            Vec::new()
        };
        Ok(serde_json::json!({"status": if done {"passed"} else {"running"}, "commands": commands}).to_string())
    }
}

fn session(max_frames: u64) -> (tempfile::TempDir, TestSession) {
    let directory = tempfile::tempdir().unwrap();
    let evidence = Evidence::new(directory.path().join("run"), directory.path(), "case", false).unwrap();
    let descriptor = TestDescriptor {
        id: "Cases.Wait".into(),
        name: "Wait".into(),
        language: TestLanguage::Csharp,
        source: SourceLocation {
            file: "Cases.cs".into(),
            line: 10,
        },
        options: TestOptions {
            max_frames,
            ..TestOptions::default()
        },
        covers: Vec::new(),
        parameters: Vec::new(),
    };
    (directory, TestSession::new(descriptor, evidence, BTreeMap::new()))
}

#[test]
fn frame_timeout_finishes_async_cleanup_before_releasing_the_host() {
    let (_directory, mut session) = session(2);
    let mut host = Backend {
        cleanup_frames: 2,
        ..Backend::default()
    };
    pollster::block_on(session.start_managed(&mut host, None)).unwrap();
    assert_eq!(
        pollster::block_on(session.advance(&mut host)).status,
        TestStatus::Running
    );
    assert_eq!(
        pollster::block_on(session.advance(&mut host)).status,
        TestStatus::Running
    );
    assert_eq!(
        pollster::block_on(session.advance(&mut host)).status,
        TestStatus::Failed
    );
    assert_eq!(host.frame, 2);
    let result = pollster::block_on(session.finish(&mut host, false));
    assert_eq!(host.frame, 4);
    assert_eq!(host.shutdowns, 1);
    assert_eq!(result.status, TestStatus::Failed);
    assert_eq!(result.failures.len(), 1);
    assert_eq!(result.failures[0].kind, FailureKind::Timeout);
    assert_eq!(result.failures[0].source.as_ref().unwrap().line, 10);
}

#[test]
fn the_time_limit_counts_from_the_first_frame() {
    let (_directory, mut session) = session(1000);
    session.descriptor.options.timeout_ms = 50;
    let mut host = Backend::default();
    std::thread::sleep(Duration::from_millis(100));
    pollster::block_on(session.start_managed(&mut host, None)).unwrap();
    assert_eq!(
        pollster::block_on(session.advance(&mut host)).status,
        TestStatus::Running
    );
    std::thread::sleep(Duration::from_millis(100));
    let progress = pollster::block_on(session.advance(&mut host));
    assert_eq!(progress.status, TestStatus::Failed);
    let failure = &progress.failures[0];
    assert_eq!(failure.kind, FailureKind::Timeout);
    assert_eq!(failure.message, "test exceeded its time budget of 50 ms");
    assert_eq!((failure.frame, failure.fixed_tick), (Some(1), Some(0)));
}

#[test]
fn what_a_test_asks_of_its_instances_goes_to_the_runner_once_and_its_events_come_before_the_frame() {
    use acacia_test::{TestInstanceEvent, TestInstanceSpec};
    let (_directory, mut session) = session(1000);
    let spawn = TestCommand::SpawnInstance {
        spec: TestInstanceSpec::server("server"),
        source: None,
    };
    let wait = TestCommand::AwaitLaunchValue {
        name: "server".into(),
        key: "net.bound.quic".into(),
        timeout_ms: 500,
        source: None,
    };
    let mut host = Backend {
        poll_commands: vec![
            spawn.clone(),
            TestCommand::Observe {
                name: "seen".into(),
                value: true.into(),
            },
            wait.clone(),
        ],
        ..Backend::default()
    };
    pollster::block_on(session.start_managed(&mut host, None)).unwrap();
    let progress = pollster::block_on(session.advance(&mut host));
    assert_eq!(progress.commands, [spawn, wait]);
    assert_eq!(progress.status, TestStatus::Running);

    let progress = pollster::block_on(session.advance_instances(&mut host, Vec::new(), Duration::ZERO));
    assert!(progress.commands.is_empty());
    assert!(host.instance_requests.is_empty());
    assert_eq!(host.frame, 2);

    let events = vec![TestInstanceEvent::Published {
        name: "server".into(),
        key: "net.bound.quic".into(),
        value: "quic://127.0.0.1:7".into(),
    }];
    let progress = pollster::block_on(session.advance_instances(&mut host, events, Duration::ZERO));
    assert_eq!(host.frame, 3);
    assert_eq!(
        host.instance_requests,
        [(
            2,
            serde_json::json!([{
                "kind": "published", "name": "server", "key": "net.bound.quic", "value": "quic://127.0.0.1:7"
            }])
        )]
    );
    assert_eq!(progress.commands, [TestCommand::StopInstance { name: "client".into() }]);

    host.complete_body = true;
    host.poll_commands = vec![TestCommand::StopInstance { name: "late".into() }];
    assert_eq!(
        pollster::block_on(session.advance(&mut host)).status,
        TestStatus::Passed
    );
    let stopped = vec![TestInstanceEvent::Stopped { name: "client".into() }];
    pollster::block_on(session.advance_instances(&mut host, stopped, Duration::ZERO));
    assert_eq!(host.instance_requests.len(), 1, "a test that ended takes no events");
    let result = pollster::block_on(session.finish(&mut host, false));
    assert_eq!(result.status, TestStatus::Passed, "{:?}", result.failures);
    assert_eq!(result.observations.len(), 1);
}

#[test]
fn the_time_limit_does_not_count_what_the_runner_paused_for() {
    let (_directory, mut session) = session(1000);
    session.descriptor.options.timeout_ms = 50;
    let mut host = Backend::default();
    pollster::block_on(session.start_managed(&mut host, None)).unwrap();
    let paused = Duration::from_secs(3600);
    assert_eq!(
        pollster::block_on(session.advance_instances(&mut host, Vec::new(), paused)).status,
        TestStatus::Running,
        "the pause before the first frame is before the limit began"
    );
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        pollster::block_on(session.advance_instances(&mut host, Vec::new(), paused)).status,
        TestStatus::Running
    );
    assert_eq!(
        pollster::block_on(session.advance(&mut host)).status,
        TestStatus::Running
    );
    assert_eq!(host.frame, 3);
}

#[test]
fn cancellation_cannot_hide_cleanup_failure_or_wait_forever() {
    let (_directory, mut session) = session(1000);
    let mut host = Backend {
        cleanup_frames: u64::MAX,
        fail_shutdown: true,
        ..Backend::default()
    };
    pollster::block_on(session.start_managed(&mut host, None)).unwrap();
    let result = pollster::block_on(session.finish(&mut host, true));
    assert_eq!(host.frame, 120);
    assert_eq!(host.shutdowns, 1);
    assert_eq!(result.status, TestStatus::Failed);
    assert!(
        result
            .failures
            .iter()
            .any(|failure| failure.kind == FailureKind::Canceled)
    );
    assert!(
        result
            .failures
            .iter()
            .any(|failure| failure.message.contains("120 frames"))
    );
    assert!(
        result
            .failures
            .iter()
            .any(|failure| failure.message == "shutdown failed")
    );
}

#[test]
fn clean_completion_and_cancellation_have_distinct_results() {
    for cancel in [false, true] {
        let (_directory, mut session) = session(10);
        let mut host = Backend {
            complete_body: !cancel,
            ..Backend::default()
        };
        pollster::block_on(session.start_managed(&mut host, None)).unwrap();
        let result = pollster::block_on(session.finish(&mut host, cancel));
        assert_eq!(
            result.status,
            if cancel {
                TestStatus::Canceled
            } else {
                TestStatus::Passed
            }
        );
        assert_eq!(host.shutdowns, 1);
    }
}

#[test]
fn ui_failure_retains_its_call_site_and_still_finishes_scoped_cleanup() {
    let (_directory, mut session) = session(10);
    let mut host = Backend {
        cleanup_frames: 2,
        ..Backend::default()
    };
    pollster::block_on(session.accept(
        &mut host,
        TestProgress {
            status: TestStatus::Passed,
            commands: vec![TestCommand::UI {
                target: acacia_test::UITestTarget::fixture("Hud", "choice"),
                action: acacia_test::UITestAction::Click,
                source: Some(SourceLocation {
                    file: "Cases.cs".into(),
                    line: 24,
                }),
            }],
            frames: 0,
            fixed_ticks: 0,
            failures: Vec::new(),
            logs: Vec::new(),
        },
    ))
    .unwrap();
    let result = pollster::block_on(session.finish(&mut host, false));
    assert_eq!(result.status, TestStatus::Failed);
    assert_eq!(result.failures.len(), 1);
    assert_eq!(result.failures[0].kind, FailureKind::Capability);
    assert_eq!(result.failures[0].source.as_ref().unwrap().line, 24);
    assert_eq!(host.frame, 2);
    assert_eq!(host.shutdowns, 1);
}

#[test]
fn pending_frame_capture_retains_the_host_until_image_evidence_is_ready() {
    use std::{
        future::Future,
        task::{Context, Poll, Waker},
    };
    let (_directory, mut session) = session(10);
    let pixels = image::RgbaImage::from_pixel(2, 1, image::Rgba([255, 0, 0, 255]));
    let mut host = Backend {
        frame: 1,
        capture: Some(pixels.clone()),
        ..Backend::default()
    };
    let path = session.artifact_root().join("images/frame.actual.png");
    let mut pending = Box::pin(session.accept(
        &mut host,
        TestProgress {
            status: TestStatus::Passed,
            commands: vec![TestCommand::CaptureFrame {
                name: "frame".into(),
                compare: None,
                source: None,
            }],
            frames: 1,
            fixed_ticks: 0,
            failures: Vec::new(),
            logs: Vec::new(),
        },
    ));
    assert!(matches!(
        pending.as_mut().poll(&mut Context::from_waker(Waker::noop())),
        Poll::Pending
    ));
    assert!(!path.exists());
    pollster::block_on(pending).unwrap();
    assert_eq!(host.capture_polls, 2);
    assert_eq!(host.shutdowns, 0);
    assert_eq!(image::open(&path).unwrap().into_rgba8(), pixels);
    let result = pollster::block_on(session.finish(&mut host, false));
    assert_eq!(result.status, TestStatus::Passed);
    assert!(result.artifacts.contains(&path.to_string_lossy().into_owned()));
    assert_eq!(host.shutdowns, 1);
}

#[test]
fn failed_capture_preserves_source_and_still_awaits_cleanup() {
    let (_directory, mut session) = session(10);
    let mut host = Backend {
        cleanup_frames: 2,
        ..Backend::default()
    };
    pollster::block_on(session.accept(
        &mut host,
        TestProgress {
            status: TestStatus::Passed,
            commands: vec![TestCommand::CaptureFrame {
                name: "unavailable".into(),
                compare: None,
                source: Some(SourceLocation {
                    file: "CameraCase.cs".into(),
                    line: 20,
                }),
            }],
            frames: 0,
            fixed_ticks: 0,
            failures: Vec::new(),
            logs: Vec::new(),
        },
    ))
    .unwrap();
    let result = pollster::block_on(session.finish(&mut host, false));
    assert_eq!(result.status, TestStatus::Failed);
    assert_eq!(result.failures.len(), 1);
    assert_eq!(result.failures[0].kind, FailureKind::Capability);
    assert_eq!(result.failures[0].source.as_ref().unwrap().line, 20);
    assert_eq!(host.frame, 2);
    assert_eq!(host.shutdowns, 1);
}

#[test]
fn input_rejection_preserves_the_host_failure_kind_and_current_clock() {
    let (_directory, mut session) = session(10);
    let mut host = Backend {
        frame: 6,
        queue_gameplay_input: true,
        ..Default::default()
    };
    let state = pollster::block_on(session.advance(&mut host));
    assert_eq!(state.status, TestStatus::Failed);
    assert_eq!(state.failures.len(), 1);
    assert_eq!(state.failures[0].kind, FailureKind::Capability);
    assert_eq!(state.failures[0].frame, Some(7));
    assert_eq!(state.failures[0].fixed_tick, Some(3));
}

#[test]
fn rejected_initial_input_keeps_its_kind_and_allows_async_cleanup() {
    let (_directory, mut session) = session(10);
    let mut host = Backend {
        queue_gameplay_input: true,
        cleanup_frames: 2,
        ..Default::default()
    };
    let failure = pollster::block_on(session.start_managed(&mut host, None)).unwrap_err();
    assert_eq!(failure.kind, FailureKind::Capability);
    host.queue_gameplay_input = false;
    let result = pollster::block_on(session.finish(&mut host, true));
    assert_eq!(host.frame, 2);
    assert_eq!(host.shutdowns, 1);
    assert!(
        result
            .failures
            .iter()
            .any(|failure| failure.kind == FailureKind::Canceled)
    );
    assert!(
        !result
            .failures
            .iter()
            .any(|failure| failure.kind == FailureKind::Teardown)
    );
}

#[cfg(feature = "player")]
#[test]
fn canceling_a_running_rust_session_cancels_native_driver() {
    if std::env::var_os("ACACIA_TEST_SESSION_RUST_CANCEL").is_some() {
        let directory = tempfile::tempdir().unwrap();
        let mut descriptor = native::discover()
            .unwrap()
            .into_iter()
            .find(|test| test.name == "ApplicationCase")
            .unwrap();
        descriptor.options.host = acacia_test::TestHost::Player;
        descriptor.options.presentation = acacia_test::TestPresentation::Headless;
        let evidence = Evidence::new(directory.path().join("run"), directory.path(), &descriptor.id, false).unwrap();
        let mut app = acacia_app::App::new();
        app.add_plugins(acacia_app::DefaultPlugins);
        evidence.install(&mut app);
        acacia_runtime::NativeScriptHost::wire(&mut app).unwrap();
        native::begin(&descriptor.id, BTreeMap::new(), descriptor.options.clone()).unwrap();
        crate::runtime_host::append_driver(&mut app.world);
        acacia_runtime::NativeScriptHost::attach_authored(&mut app).unwrap();
        let mut host = crate::runtime_host::ApplicationHost::new(
            app,
            acacia_app::ControlledClock {
                frame_delta: descriptor.options.frame_delta,
                fixed_delta: descriptor.options.fixed_delta,
            },
            descriptor.options.presentation,
        )
        .unwrap();
        let session = TestSession::new(descriptor, evidence, BTreeMap::new());
        let result = pollster::block_on(session.finish(&mut host, true));
        assert_eq!(result.status, TestStatus::Canceled, "{:?}", result.failures);
        assert!(
            !result
                .failures
                .iter()
                .any(|failure| failure.kind == FailureKind::Teardown),
            "{:?}",
            result.failures
        );
        std::process::exit(0);
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .env("ACACIA_TEST_SESSION_RUST_CANCEL", "1")
        .args([
            "--exact",
            "session::tests::canceling_a_running_rust_session_cancels_native_driver",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
