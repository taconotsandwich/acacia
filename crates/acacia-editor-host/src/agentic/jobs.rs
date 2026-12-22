use super::*;
use acacia_editor::session::{EditorJobId, EditorJobSnapshot, EditorJobStatus, RunJobSnapshot};
use acacia_editor_protocol::jobs::{Job, JobId, JobStatus, JobStore, duration_ms, output};
use acacia_scripting_tools::{AgenticCall, AgenticInvocation, AgenticOutcome, RouteKind};
use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

fn unix_time_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// How long a cancelled invocation gets to settle before the session stops
/// waiting for it.
#[cfg(not(test))]
const CANCEL_GRACE: Duration = Duration::from_secs(5);
#[cfg(test)]
const CANCEL_GRACE: Duration = Duration::from_millis(100);

const MAX_JOBS: usize = 128;
const MAX_PENDING: usize = 64;
const MAX_RETAINED_BYTES: usize = MAX_MESSAGE_BYTES * 2;
const OUTCOME_RESERVE: usize = MAX_JOBS * MAX_BATCH * 256;
// Leave room for the largest event page and observation envelope.
const MAX_RESULT_BYTES: usize = MAX_MESSAGE_BYTES - 1024 * 1024 - MAX_BATCH * 256 - 8192;

mod adopt;
mod atomic;
mod builtin;
pub(crate) use adopt::{adopt_session_jobs, run_of_session_job};
pub(crate) use atomic::atomic_refusal;
use atomic::{revision_conflict, run_atomic};
pub(super) use builtin::{artifact_descriptor, cancel_call, cancel_descriptor, read_only_refusal, status_descriptor};

#[derive(Default)]
pub(crate) struct Jobs {
    runs: BTreeMap<u64, Run>,
    next: u64,
    /// The last session job looked at for adoption.
    seen: Option<EditorJobId>,
}

struct Call {
    call: AgenticCall,
    provider: Option<ExtensionProvider>,
}

struct Run {
    id: String,
    label: String,
    progress_percent: u8,
    message: String,
    /// This run stands for a session job that something else started, and has no
    /// steps of its own.
    adopted: bool,
    /// The session jobs this run waited for, which are forgotten with it.
    session_jobs: Vec<EditorJobId>,
    project: Option<PathBuf>,
    calls: VecDeque<Call>,
    pending: Option<Call>,
    /// The job a [`routes::RouteKind::Job`] step started, or the adopted one.
    /// The step lasts as long as the job does.
    following: Option<EditorJobId>,
    following_cancelled: bool,
    results: Vec<Value>,
    batch: bool,
    atomic: bool,
    expect_revision: Option<u64>,
    max_bytes: usize,
    retained_bytes: usize,
    text_bytes: usize,
    status: JobStatus,
    cancel: bool,
    cancelled_at: Option<Instant>,
    /// Abandon at the next step without waiting out the grace period.
    abandon: bool,
    result: Option<Value>,
    queued_at_ms: u64,
    started_at_ms: Option<u64>,
    started_instant: Option<Instant>,
    duration_ms: Option<f64>,
}

impl Run {
    fn new(id: String, label: String, project: Option<PathBuf>) -> Self {
        Self {
            message: format!("Queued {label}."),
            id,
            label,
            progress_percent: 0,
            adopted: false,
            session_jobs: Vec::new(),
            project,
            calls: VecDeque::new(),
            pending: None,
            following: None,
            following_cancelled: false,
            results: Vec::new(),
            batch: false,
            atomic: false,
            expect_revision: None,
            max_bytes: DEFAULT_RUN_MAX_BYTES,
            retained_bytes: 0,
            text_bytes: 0,
            status: JobStatus::Queued,
            cancel: false,
            cancelled_at: None,
            abandon: false,
            result: None,
            queued_at_ms: unix_time_ms(),
            started_at_ms: None,
            started_instant: None,
            duration_ms: None,
        }
    }

    fn start(&mut self) {
        if self.started_instant.is_none() {
            self.started_instant = Some(Instant::now());
            self.started_at_ms = Some(unix_time_ms());
            self.message = format!("Running {}.", self.label);
        }
        self.status = JobStatus::Running;
    }

    fn follow(&mut self, job: EditorJobId) {
        self.following = Some(job);
        self.session_jobs.push(job);
    }

    /// Show how far the followed job is, as one step among the others, and
    /// answer whether that moved the run's progress or message. An adopted run
    /// is that job, so it waits, starts and ends when the job does.
    fn show_followed(&mut self, job: &EditorJobSnapshot) -> bool {
        let steps = self.results.len() + self.calls.len() + 1;
        let before = (self.progress_percent, self.message.clone());
        self.progress_percent = ((100 * self.results.len() + usize::from(job.progress_percent)) / steps) as u8;
        self.say(&job.message);
        let moved = before != (self.progress_percent, self.message.clone());
        if self.adopted {
            self.status = match job.started_at_ms {
                Some(_) => JobStatus::Running,
                None => JobStatus::Queued,
            };
            self.started_at_ms = job.started_at_ms;
            self.duration_ms = job
                .duration_ms
                .map(|ms| duration_ms(Duration::from_secs_f64(ms / 1000.0)));
        }
        moved
    }

    fn say(&mut self, message: &str) {
        self.message = output::job_message(message);
    }

    fn terminal(&self) -> bool {
        self.status.is_terminal()
    }
    fn abandon_due(&self) -> bool {
        self.abandon || self.cancelled_at.is_some_and(|at| at.elapsed() >= CANCEL_GRACE)
    }
    /// The run as the Tasks panel shows it. A run nothing waits for any longer
    /// counts as cancelled there.
    fn shown(&self) -> RunJobSnapshot {
        RunJobSnapshot {
            id: self.id.clone(),
            label: self.label.clone(),
            status: match self.status {
                JobStatus::Queued => EditorJobStatus::Queued,
                JobStatus::Running => EditorJobStatus::Running,
                JobStatus::Succeeded => EditorJobStatus::Succeeded,
                JobStatus::Failed => EditorJobStatus::Failed,
                JobStatus::Cancelled | JobStatus::Abandoned | JobStatus::Interrupted => EditorJobStatus::Cancelled,
            },
            progress_percent: self.progress_percent,
            message: self.message.clone(),
            queued_at_ms: self.queued_at_ms,
            started_at_ms: self.started_at_ms,
            duration_ms: self.duration_ms,
        }
    }

    /// The run as it stands now, handing over its result: the board keeps it.
    fn posted(&mut self) -> Job {
        Job {
            job_id: JobId::from_text(self.id.as_str()),
            label: self.label.clone(),
            status: self.status,
            progress_percent: self.progress_percent,
            message: self.message.clone(),
            cancellation_requested: self.cancel,
            result: self.result.take(),
            queued_at_ms: self.queued_at_ms,
            started_at_ms: self.started_at_ms,
            duration_ms: self.duration_ms,
        }
    }
}

impl Jobs {
    /// The run that waits or waited for `job`.
    fn run_of(&self, job: EditorJobId) -> Option<&Run> {
        self.runs.values().find(|run| run.session_jobs.contains(&job))
    }

    fn retained_bytes(&self) -> usize {
        self.runs.values().map(|run| run.retained_bytes).sum()
    }
    pub(crate) fn pending(&self) -> bool {
        self.runs.values().any(|run| !run.terminal())
    }

    /// Whether editor extension code is in flight. A run between steps, or
    /// following a job, holds no extension code, so it blocks no reload.
    pub(crate) fn handlers_pending(&self) -> bool {
        self.runs.values().any(|run| run.pending.is_some())
    }

    pub(crate) fn cancel_all(&mut self) {
        for run in self.runs.values_mut().filter(|run| !run.terminal()) {
            run.cancel = true;
        }
    }

    /// Give up on every run at its next step. Shutting down leaves no later tick
    /// to wait for them on.
    pub(crate) fn abandon_all(&mut self) {
        for run in self.runs.values_mut().filter(|run| !run.terminal()) {
            run.cancel = true;
            run.abandon = true;
        }
    }

    pub(crate) fn cancel_handlers(&mut self) {
        for run in self.runs.values_mut().filter(|run| run.pending.is_some()) {
            run.cancel = true;
        }
    }

    /// Drop the oldest finished runs until `reserve` more fit, answering with
    /// those dropped.
    fn trim(&mut self, reserve: usize) -> Result<Vec<Run>, RouteError> {
        let mut forgotten = Vec::new();
        while self.runs.len() + reserve > MAX_JOBS
            || self.runs.values().map(|run| run.retained_bytes).sum::<usize>() > MAX_RETAINED_BYTES
        {
            let Some(key) = self.runs.iter().find_map(|(key, run)| run.terminal().then_some(*key)) else {
                return Err(RouteError::new(
                    "busy",
                    "Too many pending invocations; observe or cancel existing jobs",
                ));
            };
            forgotten.extend(self.runs.remove(&key));
        }
        Ok(forgotten)
    }
}

fn forget(services: &EditorServices, runs: Vec<Run>) {
    let mut session = services.session().borrow_mut();
    for run in runs {
        services.agentic_board.forget(&run.id);
        session.remove_run_job(&run.id);
        for job in run.session_jobs {
            session.forget_finished_job(job);
        }
    }
}

/// What `calls` do, as the board and the Tasks panel name them.
fn label(calls: &VecDeque<Call>) -> String {
    let first = calls.front().map_or("", |call| &call.call.operation);
    match calls.len() {
        0 | 1 => first.to_owned(),
        more => format!("{first} and {} more", more - 1),
    }
}

pub(super) fn submit(services: &EditorServices, args: RunArguments) -> Result<Value, RouteError> {
    if !services.accepting_agentic() {
        return Err(RouteError::new(
            "session_retiring",
            "The session is stopping or reloading; wait for its pending work to settle",
        ));
    }
    let max_bytes = args.max_bytes.unwrap_or(DEFAULT_RUN_MAX_BYTES);
    if !(MIN_RUN_MAX_BYTES..=MAX_RUN_MAX_BYTES).contains(&max_bytes) {
        return Err(RouteError::new(
            "invalid_arguments",
            format!("maxBytes must be {MIN_RUN_MAX_BYTES}–{MAX_RUN_MAX_BYTES}"),
        ));
    }
    let atomic = args.atomic;
    let expect_revision = args.expect_revision;
    let read_only = args.read_only;
    #[cfg(feature = "acacia-agent")]
    let caller = args.caller;
    // An atomic run answers once for all its steps.
    let batch = args.batch.is_some() && !atomic;
    let calls = args.calls()?;
    let tools = tools(services)?;
    let calls = calls
        .into_iter()
        .map(|call| {
            let tool = tools
                .iter()
                .find(|tool| tool.descriptor.name == call.operation)
                .ok_or_else(|| {
                    let message = format!("No operation '{}' is loaded", call.operation);
                    missing_tool(services, &call.operation, message)
                })?;
            #[cfg(feature = "acacia-agent")]
            if !agent::reaches(caller, &tool.descriptor) {
                return Err(agent::refusal(&call.operation));
            }
            if let Some(refusal) = wrong_scope(services, &call.operation, tool.descriptor.scope) {
                return Err(refusal);
            }
            if read_only && tool.descriptor.kind != RouteKind::Query {
                return Err(read_only_refusal(&call.operation));
            }
            Ok(Call {
                call,
                provider: tool.provider,
            })
        })
        .collect::<Result<VecDeque<_>, RouteError>>()?;
    for call in calls.iter().filter(|call| call.provider.is_none()) {
        let Some(spec) = routes::route_spec(&call.call.operation) else {
            continue;
        };
        let request = acacia_editor_protocol::agentic::request(&call.call.operation, call.call.args.clone())
            .map_err(|error| RouteError::new("invalid_arguments", error.to_string()))?;
        routes::validate_argument_types(spec, &request.arguments)
            .map_err(|error| RouteError::new("invalid_arguments", error.to_string()))?;
    }
    if atomic
        && let Some(refusal) = calls
            .iter()
            .filter(|call| call.provider.is_none())
            .find_map(|call| atomic_refusal(&call.call.operation))
    {
        return Err(RouteError::new("not_atomic", refusal));
    }
    let mut jobs = services.agentic_jobs.borrow_mut();
    let submitted = jobs.runs.values().filter(|run| !run.terminal() && !run.adopted);
    if submitted.count() >= MAX_PENDING
        && !calls
            .iter()
            .all(|call| call.call.operation == routes::api::EDITOR_SESSION_JOBS_CANCEL)
    {
        return Err(RouteError::new(
            "busy",
            "Too many pending invocations; observe or cancel existing jobs",
        ));
    }
    forget(services, jobs.trim(1)?);
    jobs.next += 1;
    let sequence = jobs.next;
    let id = JobId::new(services.agentic_board.events().id(), sequence).to_string();
    let mut run = Run {
        batch,
        atomic,
        expect_revision,
        max_bytes,
        ..Run::new(id, label(&calls), services.project_root())
    };
    run.calls = calls;
    services.session().borrow_mut().add_run_job(run.shown());
    let posted = run.posted();
    let value = json!(posted);
    services.agentic_board.post(posted, run.project.as_deref());
    jobs.runs.insert(sequence, run);
    Ok(value)
}

pub(crate) fn pump(services: &EditorServices, metrics: EditorSurfaceMetrics) {
    if services.agentic_pumping.replace(true) {
        return;
    }
    struct PumpGuard<'a>(&'a std::cell::Cell<bool>);
    impl Drop for PumpGuard<'_> {
        fn drop(&mut self) {
            self.0.set(false);
        }
    }
    let _guard = PumpGuard(&services.agentic_pumping);
    let keys: Vec<_> = services
        .agentic_jobs
        .borrow()
        .runs
        .iter()
        .filter_map(|(key, run)| (!run.terminal()).then_some(*key))
        .collect();
    let mut shown = false;
    // At most one batch step per job per tick, with no session/registry borrow
    // held across user callbacks. Awaiting a tool never blocks the owner loop.
    for key in keys {
        let Some(mut run) = services.agentic_jobs.borrow_mut().runs.remove(&key) else {
            continue;
        };
        services.agentic_project.borrow_mut().clone_from(&run.project);
        let followed = run.following;
        let stepped = advance(services, metrics, &mut run);
        shown |= services.session().borrow_mut().update_run_job(run.shown());
        let posted = run.posted();
        services.agentic_board.post(posted, run.project.as_deref());
        match run.following {
            Some(job) => services.background().hand_over_run(job, &run.id),
            // A worker process ends the record of the run it worked for, and
            // this run has more steps.
            None if followed.is_some() && !run.terminal() => {
                services.agentic_board.record_again(&run.id, run.project.as_deref());
            }
            None => {}
        }
        if run.terminal() {
            // Whoever this wakes reads the job, so the board has its end by now.
            services
                .agentic_board
                .events()
                .push("job.completed", json!({"jobId":run.id,"status":run.status}));
        }
        if stepped {
            // After the post, so the Tasks panel is never ahead of the board.
            services.session().borrow_mut().publish_snapshot();
        }
        services.agentic_jobs.borrow_mut().runs.insert(key, run);
    }
    // Whatever the steps, the editor's windows, a saved file or Play started
    // since the last pump. A step that started a job follows it by now.
    shown |= adopt_session_jobs(services);
    let forgotten = services.agentic_jobs.borrow_mut().trim(0).unwrap_or_default();
    if shown || !forgotten.is_empty() {
        forget(services, forgotten);
        services.session().borrow_mut().publish_snapshot();
    }
}

/// Whether the project `run`, which has not ended, was made in is still open.
/// Opening one, even the same again, drops the run jobs the session shows.
fn in_open_project(services: &EditorServices, run: &Run) -> bool {
    run.project == services.project_root()
        && services
            .session()
            .borrow()
            .run_jobs()
            .iter()
            .any(|job| job.id == run.id)
}

/// Take `run` one step on, and answer whether a step ended.
fn advance(services: &EditorServices, metrics: EditorSurfaceMetrics, run: &mut Run) -> bool {
    if services.agentic_stopping()
        || services.agentic_board.cancel_requested(&run.id)
        || !in_open_project(services, run)
    {
        run.cancel = true;
    }
    if services.extension_reload_pending() {
        // A reload waits only for handlers in flight, so those are told to stop
        // and a run between steps holds still: its next step may need the
        // reloaded code.
        if run.pending.is_some() {
            run.cancel = true;
        } else if run.following.is_none() && !run.cancel {
            return false;
        }
    }
    if run.cancel {
        run.cancelled_at.get_or_insert_with(Instant::now);
    }
    if !run.adopted {
        run.start();
    }
    let _span = tracing::info_span!(
        target: "acacia::editor_host",
        "agentic_job_step",
        job_id = %run.id,
    )
    .entered();
    let followed = run.following.is_some();
    let mut made = None;
    let result = if let Some(job) = run.following {
        let Some(outcome) = follow_job(services, run, job, &mut made) else {
            return false;
        };
        run.following = None;
        outcome
    } else if let Some(call) = run.pending.take() {
        let result = poll_provider(services, run, &call, false);
        match result {
            Ok(AgenticInvocation::Pending) => {
                run.pending = Some(call);
                return false;
            }
            Ok(AgenticInvocation::Complete { outcome }) => outcome,
            Err(error) => AgenticOutcome::Failure { error },
        }
    } else if run.cancel {
        AgenticOutcome::Failure {
            error: RouteError::new("cancelled", "Invocation cancelled before its next step"),
        }
    } else if let Some(conflict) = revision_conflict(services, run) {
        run.calls.clear();
        AgenticOutcome::Failure { error: conflict }
    } else if run.atomic {
        run_atomic(services, metrics, run)
    } else if let Some(call) = run.calls.pop_front() {
        let outcome = if call.provider.is_some() {
            poll_provider(services, run, &call, true)
        } else {
            let mut started = None;
            let result = services.agentic_board.timed(Some(&run.id), &call.call.operation, || {
                native_call(services, metrics, &call.call, &mut started)
            });
            if let Some(job) = started {
                run.follow(job);
                return false;
            }
            Ok(AgenticInvocation::Complete {
                outcome: AgenticOutcome::from(result),
            })
        };
        match outcome {
            Ok(AgenticInvocation::Pending) => {
                run.pending = Some(call);
                return false;
            }
            Ok(AgenticInvocation::Complete { outcome }) => outcome,
            Err(error) => AgenticOutcome::Failure { error },
        }
    } else {
        return false;
    };
    let error = match &result {
        AgenticOutcome::Failure { error } => Some(error.clone()),
        _ => None,
    };
    let in_open_project = in_open_project(services, run);
    let mut value = json!(result);
    if let Some(made) = made {
        value["value"] = made;
    }
    // Bound each retained step and the combined result; large batches cannot
    // accumulate an unbounded set of image or JSON payloads while awaiting.
    let other_bytes = services.agentic_jobs.borrow().retained_bytes();
    let available = (MAX_RETAINED_BYTES - OUTCOME_RESERVE)
        .saturating_sub(other_bytes + run.retained_bytes)
        .min(MAX_RESULT_BYTES.saturating_sub(run.retained_bytes))
        .max(256);
    let part = run.results.len() as u64 + 1;
    let value = output::bounded_to(
        value,
        run.max_bytes.saturating_sub(run.text_bytes).max(128),
        available,
        &mut |text| {
            services
                .agentic_board
                .spill(&run.id, part, text, run.project.as_deref())
        },
    );
    run.text_bytes += output::text_bytes(&value);
    run.retained_bytes += value.to_string().len();
    run.results.push(value);
    services.agentic_board.events().push(
        "operation.completed",
        json!({"jobId":run.id,"step":run.results.len(),"success":error.is_none()}),
    );
    if error.is_some() || run.calls.is_empty() || run.cancel {
        let abandoned = error.as_ref().is_some_and(|error| error.code == "abandoned");
        let cancelled = error.as_ref().is_some_and(|error| error.code == "cancelled")
            || (error.is_none() && run.cancel && !run.calls.is_empty());
        run.status = if abandoned {
            JobStatus::Abandoned
        } else if cancelled {
            JobStatus::Cancelled
        } else if error.is_some() {
            JobStatus::Failed
        } else {
            JobStatus::Succeeded
        };
        if let Some(started) = run.started_instant {
            run.duration_ms = Some(duration_ms(started.elapsed()));
        }
        match &error {
            Some(error) => run.say(&error.message),
            None if cancelled => run.message = format!("Cancelled {}.", run.label),
            None => {
                run.progress_percent = 100;
                if run.batch || !followed {
                    run.message = format!("Completed {}.", run.label);
                }
            }
        }
        let value = if run.batch {
            output::batch(
                json!({"results":std::mem::take(&mut run.results),"stoppedOnError":error.is_some()}),
                run.max_bytes,
                // Part 0 is the batch as a whole; its steps count from 1.
                &mut |text| services.agentic_board.spill(&run.id, 0, text, run.project.as_deref()),
            )
        } else {
            run.results.pop().unwrap_or(Value::Null)
        };
        // Individual outcomes are already bounded, including images.
        run.retained_bytes = value.to_string().len();
        run.result = Some(value);
        if in_open_project && abandoned {
            services
                .session()
                .borrow_mut()
                .push_console_entry(acacia_editor::state::ConsoleEntry::warn(
                    format!(
                        "{} ignored cancellation and was abandoned; its work may still be running.",
                        run.label
                    ),
                    "agentic",
                ));
        }
    } else {
        let total = run.results.len() + run.calls.len();
        run.progress_percent = (100 * run.results.len() / total) as u8;
        if let Some(next) = run.calls.front() {
            run.message = format!("Running {}.", next.call.operation);
        }
    }
    true
}

/// What a step whose route began work answers once that is over: what the work
/// made, or how it ended when it made nothing.
fn work_result(result: Option<Value>, message: String) -> Value {
    result.unwrap_or_else(|| json!({"message":message}))
}

/// How the followed job ended, once it has. A cancelled run cancels the job
/// once and then waits for it like any other: it may take time to stop. `made`
/// gets what the job made before it failed.
fn follow_job(
    services: &EditorServices,
    run: &mut Run,
    id: EditorJobId,
    made: &mut Option<Value>,
) -> Option<AgenticOutcome> {
    let Some(job) = services.session().borrow().job(id) else {
        // Only opening a project drops a job that a run still waits for.
        return Some(AgenticOutcome::Failure {
            error: RouteError::new("cancelled", "The project closed before this job finished"),
        });
    };
    if run.show_followed(&job) {
        services.agentic_board.events().push(
            "job.progress",
            json!({"jobId":run.id,"progressPercent":run.progress_percent,"message":run.message}),
        );
    }
    match job.status {
        EditorJobStatus::Queued | EditorJobStatus::Running => {
            if run.abandon_due() {
                return Some(AgenticOutcome::Failure {
                    error: RouteError::new(
                        "abandoned",
                        "The job ignored cancellation and was abandoned; it may still be running",
                    ),
                });
            }
            if run.cancel && !std::mem::replace(&mut run.following_cancelled, true) {
                let mut session = services.session().borrow_mut();
                services.background().cancel_job(&mut session, id);
                session.publish_snapshot();
            }
            None
        }
        EditorJobStatus::Succeeded => Some(AgenticOutcome::Success {
            value: work_result(job.result, job.message),
        }),
        EditorJobStatus::Failed => {
            *made = job.result;
            Some(AgenticOutcome::Failure {
                error: RouteError::new(
                    job.error_kind
                        .map_or_else(|| "Failed".into(), |kind| format!("{kind:?}")),
                    job.message,
                ),
            })
        }
        EditorJobStatus::Cancelled => Some(AgenticOutcome::Failure {
            error: RouteError::new("cancelled", job.message),
        }),
    }
}

fn poll_provider(
    services: &EditorServices,
    run: &Run,
    call: &Call,
    start: bool,
) -> Result<AgenticInvocation, RouteError> {
    let owner = call
        .provider
        .ok_or_else(|| RouteError::new("invalid_provider", "Invocation provider is missing"))?;
    let id = run.id.clone();
    let request = if start {
        RouteRequest::Start {
            id,
            call: call.call.clone(),
        }
    } else if run.abandon_due() {
        RouteRequest::Abandon { id }
    } else if run.cancel {
        RouteRequest::Cancel { id }
    } else {
        RouteRequest::Poll { id }
    };
    services.agentic_board.timed(Some(&run.id), &call.call.operation, || {
        provider(services, owner).invoke(&request)
    })
}

/// Call a built-in operation. One whose work goes on names its job in `started`,
/// and then the job's end is the answer, whatever this returned: a job that
/// could not start has already failed with the reason.
fn native_call(
    services: &EditorServices,
    metrics: EditorSurfaceMetrics,
    call: &AgenticCall,
    started: &mut Option<EditorJobId>,
) -> Result<Value, RouteError> {
    if call.operation == routes::api::EDITOR_SESSION_JOBS_CANCEL {
        return cancel_call(
            &services.agentic_board,
            call.args.clone(),
            services.project_root().as_deref(),
        );
    }
    if call.operation == routes::api::EDITOR_SESSION_STATUS {
        return Ok(services.agentic_board.status(&services.session().borrow().snapshot()));
    }
    if call.operation == routes::api::PROJECT_JOBS_READ_ARTIFACT {
        return JobStore::read_artifact(services.project_root().as_deref(), call.args.clone());
    }
    let request = acacia_editor_protocol::agentic::request(&call.operation, call.args.clone())
        .map_err(|error| RouteError::new("invalid_arguments", error.to_string()))?;
    let outcome = services.dispatch_from(
        &acacia_editor::host::EditorHost,
        metrics,
        &request,
        crate::live_routes::RouteCaller::Run,
    );
    let response = outcome.response;
    if let Some(crate::live_routes::RouteWork::Running(job)) = outcome.work {
        *started = Some(job);
    }
    if let Some(error) = response.error {
        return Err(RouteError::new(format!("{:?}", error.kind), error.message));
    }
    let value = response.value.map(serde_json::to_value).transpose();
    let value = value.map_err(|error| RouteError::new("invalid_result", error.to_string()))?;
    Ok(match outcome.work {
        Some(_) => work_result(value, response.message),
        None => value.unwrap_or_default(),
    })
}
