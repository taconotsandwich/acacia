use crate::{TestImage, TestTarget, worker::WorkerClient};
use acacia_test::{
    FailureKind, TestDescriptor, TestEvent, TestFailure, TestHost, TestResult, TestSessionRequest, TestSessionResponse,
    TestStatus,
};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// Runs one case from a packaged Android or iOS simulator image on the named
/// device. The device lease is taken and released by the case's worker.
pub fn run_image_case(
    image: &TestImage,
    descriptor: &TestDescriptor,
    device: &str,
    artifact_root: &Path,
    canceled: Arc<AtomicBool>,
) -> TestResult {
    let mut result = empty_result(descriptor.clone());
    if !matches!(image.target, TestTarget::Android | TestTarget::IosSimulator) {
        result.failures.push(TestFailure::new(
            FailureKind::Capability,
            "a device selector requires an Android or iOS simulator target",
        ));
        return result;
    }
    // A packaged image carries its own project; the empty root only satisfies
    // baseline upload and evidence retention.
    let project = match tempfile::tempdir() {
        Ok(project) => project,
        Err(error) => {
            result.failures.push(infrastructure(error));
            return result;
        }
    };
    let mut request = crate::TestRunRequest::new(project.path());
    request.target = image.target;
    request.device = Some(device.to_owned());
    run_case(
        image,
        project.path(),
        descriptor.clone(),
        artifact_root,
        canceled,
        &request,
        &mut |_| {},
    )
}

pub(super) fn run_case(
    image: &TestImage,
    project: &Path,
    descriptor: TestDescriptor,
    artifacts: &Path,
    canceled: Arc<AtomicBool>,
    request: &crate::TestRunRequest,
    event: &mut impl FnMut(TestEvent),
) -> TestResult {
    let _span = tracing::info_span!(
        target: "acacia::test_runner",
        "test_run_case",
        case = %descriptor.id,
    )
    .entered();
    let started = Instant::now();
    let mut result = empty_result(descriptor.clone());
    if canceled.load(Ordering::Acquire) {
        result.status = TestStatus::Canceled;
        result.failures.push(TestFailure::new(
            FailureKind::Canceled,
            "test run canceled before case startup",
        ));
        return result;
    }
    let operation = (|| {
        descriptor
            .validate()
            .map_err(|error| TestFailure::new(FailureKind::Setup, error.to_string()))?;
        std::fs::create_dir_all(artifacts).map_err(infrastructure)?;
        let user_data = tempfile::tempdir().map_err(infrastructure)?;
        let timeout = Duration::from_millis(descriptor.options.timeout_ms);
        let transport_failure = |error: String| {
            let kind = if canceled.load(Ordering::Acquire) {
                FailureKind::Canceled
            } else if started.elapsed() >= timeout {
                FailureKind::Timeout
            } else {
                FailureKind::Infrastructure
            };
            TestFailure::new(kind, error.to_string())
        };
        let mut backend = WorkerClient::spawn(
            image,
            request.device.as_deref(),
            request.grant_microphone,
            timeout,
            Arc::clone(&canceled),
            started + timeout,
        )
        .map_err(transport_failure)?;
        let session_failure = |failure: TestFailure| {
            if failure.kind == FailureKind::Infrastructure {
                let mut mapped = transport_failure(failure.message.clone());
                mapped.source = failure.source;
                mapped
            } else {
                failure
            }
        };
        let exchange = (|| {
            backend.upload_baselines(project).map_err(infrastructure)?;
            let remote = backend.is_remote();
            let import_worker = (!remote && descriptor.options.host == TestHost::Editor)
                .then(crate::import_worker::installed)
                .transpose()
                .map_err(|error| TestFailure::new(FailureKind::Setup, error))?;
            let mut response = backend
                .test_session(TestSessionRequest::Start {
                    project_root: if remote { "/project".into() } else { project.to_owned() },
                    id: descriptor.id.clone(),
                    options: Box::new(descriptor.options.clone()),
                    artifact_root: if remote {
                        "/artifacts".into()
                    } else {
                        artifacts.to_owned()
                    },
                    user_root: if remote {
                        "/user".into()
                    } else {
                        user_data.path().to_owned()
                    },
                    update_baselines: request.update_baselines,
                    import_worker,
                })
                .map_err(session_failure)?;
            let mut cancel_case = false;
            loop {
                match response {
                    TestSessionResponse::Progress { state } => {
                        for log in state.logs {
                            event(TestEvent::Log {
                                id: descriptor.id.clone(),
                                frame: log.frame,
                                level: log.level.clone(),
                                message: log.message.clone(),
                            });
                            result.logs.push(log);
                        }
                        result.frames = state.frames;
                        result.fixed_ticks = state.fixed_ticks;
                        result.failures = state.failures;
                        if state.status != TestStatus::Running {
                            break;
                        }
                    }
                    TestSessionResponse::Rejected { failure } => return Err(failure),
                    _ => {
                        return Err(infrastructure("test worker returned an unexpected case response"));
                    }
                }
                if canceled.load(Ordering::Acquire) {
                    // A responsive worker can run scoped cleanup. Cancellation
                    // while an exchange is blocked is handled by IPC containment.
                    cancel_case = true;
                    break;
                }
                response = backend
                    .test_session(TestSessionRequest::Advance)
                    .map_err(session_failure)?;
            }
            backend.begin_cleanup();
            match backend
                .test_session(TestSessionRequest::Finish { cancel: cancel_case })
                .map_err(|mut failure| {
                    if failure.kind == FailureKind::Infrastructure {
                        failure.kind = FailureKind::Teardown;
                    }
                    failure
                })? {
                TestSessionResponse::Finished { result: finished } => {
                    if finished.descriptor.id != descriptor.id || finished.status == TestStatus::Running {
                        return Err(infrastructure(
                            "worker returned a nonterminal result or the wrong case identity",
                        ));
                    }
                    for log in finished.logs.iter().skip(result.logs.len()) {
                        event(TestEvent::Log {
                            id: descriptor.id.clone(),
                            frame: log.frame,
                            level: log.level.clone(),
                            message: log.message.clone(),
                        });
                    }
                    result = *finished;
                    backend
                        .retain_evidence(project, artifacts, request.update_baselines, &mut result)
                        .map_err(infrastructure)?;
                    Ok(())
                }
                _ => Err(infrastructure("test worker omitted its final result")),
            }
        })();
        let shutdown = backend.shutdown();
        // Read after the page is gone and whatever the exchange ended in, so a case that hung or
        // failed still shows what the page said, such as a managed exception it contained.
        for log in backend.take_browser_console() {
            event(TestEvent::Log {
                id: descriptor.id.clone(),
                frame: log.frame,
                level: log.level.clone(),
                message: log.message.clone(),
            });
            result.logs.push(log);
        }
        if let Err(failure) = exchange {
            result.failures.push(failure);
        }
        shutdown.map_err(|error| TestFailure::new(FailureKind::Teardown, error))?;
        Ok::<(), TestFailure>(())
    })();
    if let Err(failure) = operation {
        result.failures.push(failure);
    }
    if !result.passed() && canceled.load(Ordering::Acquire) {
        result
            .failures
            .push(TestFailure::new(FailureKind::Canceled, "test run canceled"));
        result.status = if result
            .failures
            .iter()
            .all(|failure| failure.kind == FailureKind::Canceled)
        {
            TestStatus::Canceled
        } else {
            TestStatus::Failed
        };
    } else if !result.failures.is_empty() {
        result.status = TestStatus::Failed;
    }
    result.elapsed_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
    result
}

fn infrastructure(error: impl std::fmt::Display) -> TestFailure {
    TestFailure::new(FailureKind::Infrastructure, error.to_string())
}

pub(super) fn empty_result(descriptor: TestDescriptor) -> TestResult {
    TestResult {
        descriptor,
        status: TestStatus::Failed,
        frames: 0,
        fixed_ticks: 0,
        elapsed_ms: 0,
        failures: Vec::new(),
        observations: Vec::new(),
        artifacts: Vec::new(),
        logs: Vec::new(),
    }
}
