use super::{games::CaseGames, instances::InstanceRun, phase::Phase};
use crate::{
    TestImage, TestTarget,
    plan::{PlayPlans, StartGames, UnavailablePlans, check_test},
    worker::{STARTUP_TIMEOUT, WorkerClient},
};
use acacia_test::{
    FailureKind, TestDescriptor, TestEvent, TestFailure, TestHost, TestLog, TestResult, TestSessionRequest,
    TestSessionResponse, TestStatus,
};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// How long past a case's own limit the runner waits for the worker, which
/// ends the case between two frames and reports it with its evidence. Only a
/// frame that never ends takes the runner's limit.
const REPORT_GRACE: Duration = Duration::from_secs(2);

/// What the run built for a case.
pub(super) struct CaseSetup<'a> {
    pub(super) image: &'a TestImage,
    /// The other games of the case's Play plan.
    pub(super) games: Option<&'a StartGames>,
    /// What builds the games that the test starts itself.
    pub(super) plans: &'a mut dyn PlayPlans,
}

/// The log of a case, told line by line as it grows.
pub(super) struct CaseLog<'a> {
    id: &'a str,
    pub(super) lines: Vec<TestLog>,
    event: &'a mut dyn FnMut(TestEvent),
}

impl<'a> CaseLog<'a> {
    pub(super) fn new(id: &'a str, event: &'a mut dyn FnMut(TestEvent)) -> Self {
        Self {
            id,
            lines: Vec::new(),
            event,
        }
    }

    pub(super) fn relay(&mut self, line: TestLog) {
        (self.event)(TestEvent::Log {
            id: self.id.to_owned(),
            frame: line.frame,
            level: line.level.clone(),
            message: line.message.clone(),
        });
        self.lines.push(line);
    }
}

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
    if !descriptor.options.plan.is_empty()
        && let Err(failure) = check_test(&mut UnavailablePlans, &descriptor.options, image.target)
    {
        result.failures.push(failure);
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
        CaseSetup {
            image,
            games: None,
            plans: &mut UnavailablePlans,
        },
        project.path(),
        descriptor.clone(),
        artifact_root,
        canceled,
        &request,
        &mut |_| {},
    )
}

pub(super) fn run_case(
    setup: CaseSetup<'_>,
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
    let mut log = CaseLog::new(&descriptor.id, event);
    let mut games = CaseGames::default();
    let operation = (|| {
        descriptor
            .validate()
            .map_err(|error| TestFailure::new(FailureKind::Setup, error.to_string()))?;
        std::fs::create_dir_all(artifacts).map_err(infrastructure)?;
        let user_data = tempfile::tempdir().map_err(infrastructure)?;
        let timeout = Duration::from_millis(u64::from(descriptor.options.timeout_milliseconds));
        let mut phase = Phase::begin("starting the test worker", STARTUP_TIMEOUT);
        let mut environment = BTreeMap::new();
        if let Some(start) = setup.games {
            phase.continue_as("starting the other games of the plan");
            let Some(launch_values) = games.start(start, &phase, &canceled, &mut log)? else {
                return Ok(());
            };
            environment = launch_values;
            phase.continue_as("starting the test worker");
        }
        let mut backend = WorkerClient::spawn(
            setup.image,
            request.device.as_deref(),
            request.grant_microphone,
            STARTUP_TIMEOUT.max(timeout + REPORT_GRACE),
            Arc::clone(&canceled),
            phase.deadline(),
            &environment,
        )
        .map_err(|error| phase.failure(error, &canceled))?;
        let worker_failure = |phase: &Phase, result: &TestResult, failure: TestFailure| {
            if failure.kind != FailureKind::Infrastructure {
                return failure;
            }
            let source = failure.source.clone().unwrap_or_else(|| descriptor.source.clone());
            let mut failure = phase.failure(failure, &canceled);
            failure.source = Some(source);
            failure.frame = Some(result.frames);
            failure.fixed_tick = Some(result.fixed_ticks);
            failure
        };
        let exchange = (|| {
            phase.continue_as("loading the project and starting the test");
            backend
                .upload_baselines(project)
                .map_err(|error| worker_failure(&phase, &result, infrastructure(error)))?;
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
                .map_err(|failure| worker_failure(&phase, &result, failure))?;
            phase = Phase::begin("running the test", timeout).with_grace(REPORT_GRACE);
            backend.set_deadline(phase.deadline());
            let mut cancel_case = false;
            // The final result repeats the lines the progress brought.
            let mut worker_lines = 0;
            let mut instances = InstanceRun {
                plans: &mut *setup.plans,
                options: &descriptor.options,
                target: setup.image.target,
                artifacts,
                canceled: &canceled,
            };
            loop {
                let commands = match response {
                    TestSessionResponse::Progress { state } => {
                        worker_lines += state.logs.len();
                        for line in state.logs {
                            log.relay(line);
                        }
                        result.frames = state.frames;
                        result.fixed_ticks = state.fixed_ticks;
                        result.failures = state.failures;
                        if state.status != TestStatus::Running {
                            break;
                        }
                        state.commands
                    }
                    TestSessionResponse::Rejected { failure } => return Err(failure),
                    _ => {
                        return Err(infrastructure("test worker returned an unexpected case response"));
                    }
                };
                games.take_events(result.frames, &mut log);
                let paused = games.carry_out(commands, &mut instances, result.frames, &mut log);
                if !paused.is_zero() {
                    phase.pause(paused);
                    backend.set_deadline(phase.deadline());
                }
                games.await_instances(phase.deadline(), &canceled, result.frames, &mut log);
                if canceled.load(Ordering::Acquire) || games.failed() {
                    // A responsive worker can run scoped cleanup. Cancellation
                    // while an exchange is blocked is handled by IPC containment.
                    cancel_case = true;
                    break;
                }
                let events = games.instances.take_events();
                let paused_ms = u64::try_from(paused.as_millis()).unwrap_or(u64::MAX);
                let request = if events.is_empty() && paused_ms == 0 {
                    TestSessionRequest::Advance
                } else {
                    TestSessionRequest::AdvanceInstances { events, paused_ms }
                };
                response = backend
                    .test_session(request)
                    .map_err(|failure| worker_failure(&phase, &result, failure))?;
            }
            games.end_test(result.frames, &mut log);
            backend.begin_cleanup();
            match backend
                .test_session(TestSessionRequest::Finish { cancel: cancel_case })
                .map_err(|mut failure| {
                    if failure.kind == FailureKind::Infrastructure {
                        failure.kind = FailureKind::Teardown;
                        failure.message = format!("finishing the test failed: {}", failure.message);
                    }
                    failure
                })? {
                TestSessionResponse::Finished { result: finished } => {
                    if finished.descriptor.id != descriptor.id || finished.status == TestStatus::Running {
                        return Err(infrastructure(
                            "worker returned a nonterminal result or the wrong case identity",
                        ));
                    }
                    for line in finished.logs.iter().skip(worker_lines) {
                        log.relay(line.clone());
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
        // The end of a game can be why the exchange failed, so it is told in that case as well.
        games.end_test(result.frames, &mut log);
        let shutdown = backend.shutdown();
        // Read after the page is gone and whatever the exchange ended in, so a case that hung or
        // failed still shows what the page said, such as a managed exception it contained.
        for line in backend.take_browser_console() {
            log.relay(line);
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
    let stopped = games.stop(result.frames, &mut log);
    for path in games.instances.output_paths() {
        result.artifacts.push(path.to_string_lossy().into_owned());
    }
    if let Some(mut failure) = stopped {
        failure.source.get_or_insert_with(|| descriptor.source.clone());
        failure.frame = Some(result.frames);
        failure.fixed_tick = Some(result.fixed_ticks);
        if !canceled.load(Ordering::Acquire) {
            // The worker calls the test cancelled, which the end of the game did.
            result.failures.retain(|failure| failure.kind != FailureKind::Canceled);
        }
        result.failures.insert(0, failure);
    }
    result.logs = log.lines;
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
        measurements: Vec::new(),
        artifacts: Vec::new(),
        logs: Vec::new(),
    }
}
