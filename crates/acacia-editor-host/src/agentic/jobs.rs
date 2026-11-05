use super::*;
use acacia_editor::session::{
    EditorCommandErrorKind, EditorJobId, EditorJobKind, EditorJobOperation, EditorJobRequest,
    EditorJobStatus,
};
use acacia_scripting_tools::{AgenticCall, AgenticInvocation, AgenticOutcome, AgenticToolKind};
use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
    time::{Duration, Instant},
};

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

#[derive(Default)]
pub(crate) struct Jobs {
    runs: BTreeMap<u64, Run>,
    next: u64,
}

struct Call {
    call: AgenticCall,
    provider: Option<ExtensionProvider>,
}

struct Run {
    id: String,
    panel_id: EditorJobId,
    project: Option<PathBuf>,
    calls: VecDeque<Call>,
    pending: Option<Call>,
    /// The job a [`routes::RouteKind::Job`] step started. The step lasts as
    /// long as the job does.
    following: Option<EditorJobId>,
    following_cancelled: bool,
    results: Vec<Value>,
    batch: bool,
    atomic: bool,
    expect_revision: Option<u64>,
    max_bytes: usize,
    retained_bytes: usize,
    text_bytes: usize,
    status: AgenticJobStatus,
    cancel: bool,
    cancelled_at: Option<Instant>,
    /// Abandon at the next step without waiting out the grace period.
    abandon: bool,
    result: Option<Value>,
}

impl Run {
    fn terminal(&self) -> bool {
        self.status.is_terminal()
    }
    fn abandon_due(&self) -> bool {
        self.abandon
            || self
                .cancelled_at
                .is_some_and(|at| at.elapsed() >= CANCEL_GRACE)
    }
    /// The run as it stands now, handing over its result: the board keeps it.
    fn posted(&mut self) -> AgenticJob {
        AgenticJob {
            job_id: self.id.clone(),
            status: self.status,
            cancellation_requested: self.cancel,
            result: self.result.take(),
        }
    }
}

impl Jobs {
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

    fn trim(&mut self, reserve: usize) -> Result<Vec<(EditorJobId, String)>, AgenticError> {
        let mut forgotten = Vec::new();
        while self.runs.len() + reserve > MAX_JOBS
            || self
                .runs
                .values()
                .map(|run| run.retained_bytes)
                .sum::<usize>()
                > MAX_RETAINED_BYTES
        {
            let Some(key) = self
                .runs
                .iter()
                .find_map(|(key, run)| run.terminal().then_some(*key))
            else {
                return Err(AgenticError::new(
                    "busy",
                    "Too many pending invocations; observe or cancel existing jobs",
                ));
            };
            if let Some(run) = self.runs.remove(&key) {
                forgotten.push((run.panel_id, run.id));
            }
        }
        Ok(forgotten)
    }
}

/// The job a `jobs.cancel` call names, stopped. Answers with that job's state.
pub(super) fn cancel_call(
    board: &Board,
    args: Value,
    project: Option<&std::path::Path>,
) -> Result<Value, AgenticError> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Cancel {
        job_id: String,
    }
    let args: Cancel = serde_json::from_value(args)
        .map_err(|error| AgenticError::new("invalid_arguments", error.to_string()))?;
    board.cancel(&args.job_id, project)
}

pub(super) fn cancel_descriptor() -> AgenticToolDescriptor {
    AgenticToolDescriptor {
        name: "jobs.cancel".into(), description: "Request cooperative cancellation of an invocation, answering with that invocation's state. Completed edits are retained; observe the job until terminal.".into(), kind: AgenticToolKind::Mutation,
        input_schema: json!({"type":"object","properties":{"jobId":{"type":"string"}},"required":["jobId"],"additionalProperties":false}),
        output_schema: json!({"type":"object"}),
    }
}

pub(super) fn artifact_descriptor() -> AgenticToolDescriptor {
    AgenticToolDescriptor {
        name: "jobs.artifact".into(),
        description: "Read one page of a result too large to return whole. A truncated result names its artifact; follow nextOffset until it is null. Works after the session that ran the job has ended.".into(),
        kind: AgenticToolKind::Query,
        input_schema: json!({"type":"object","properties":{"artifact":{"type":"string"},"offset":{"type":"integer","minimum":0},"maxBytes":{"type":"integer","minimum":1,"maximum":1048576}},"required":["artifact"],"additionalProperties":false}),
        output_schema: json!({"type":"object","properties":{"text":{"type":"string"},"offset":{"type":"integer"},"nextOffset":{"type":["integer","null"]},"totalBytes":{"type":"integer"}}}),
    }
}

pub(super) fn status_descriptor() -> AgenticToolDescriptor {
    AgenticToolDescriptor {
        name: "session.status".into(),
        description: "Whether the session can take work now: ready is true with a project open, scripts settled and no build or import running. Reports the play and script states and the revisions expectRevision compares. Answers even while the session is busy.".into(),
        kind: AgenticToolKind::Query,
        input_schema: json!({"type":"object","properties":{},"additionalProperties":false}),
        output_schema: json!({"type":"object","properties":{"ready":{"type":"boolean"},"projectOpen":{"type":"boolean"},"session":{"type":"string"},"mode":{"type":"string"},"play":{"type":"string"},"scripts":{"type":"string"},"activeJobs":{"type":"integer"},"dirty":{"type":"boolean"},"worldRevision":{"type":"integer"},"assetsRevision":{"type":"integer"}}}),
    }
}

pub(super) fn read_only_refusal(operation: &str) -> AgenticError {
    AgenticError::new(
        "read_only",
        format!("{operation} is not a query, and this caller may only read"),
    )
}

pub(super) fn submit(services: &EditorServices, args: RunArguments) -> Result<Value, AgenticError> {
    if !services.accepting_agentic() {
        return Err(AgenticError::new(
            "session_retiring",
            "The session is stopping or reloading; wait for its pending work to settle",
        ));
    }
    let max_bytes = args.max_bytes.unwrap_or(64 * 1024);
    if !(1024..=MAX_MESSAGE_BYTES / 2).contains(&max_bytes) {
        return Err(AgenticError::new(
            "invalid_arguments",
            "maxBytes must be 1024–8388608",
        ));
    }
    let atomic = args.atomic;
    let expect_revision = args.expect_revision;
    let read_only = args.read_only;
    // An atomic run answers once for all its steps.
    let batch = args.batch.is_some() && !atomic;
    let calls = args.calls()?;
    let tools = descriptors(services)?;
    let calls = calls
        .into_iter()
        .map(|call| {
            let (tool, provider) = tools
                .iter()
                .find(|(tool, _)| tool.name == call.operation)
                .ok_or_else(|| {
                    AgenticError::new(
                        "missing_tool",
                        format!("No operation '{}' is loaded", call.operation),
                    )
                })?;
            if read_only && tool.kind != AgenticToolKind::Query {
                return Err(read_only_refusal(&call.operation));
            }
            Ok(Call {
                call,
                provider: *provider,
            })
        })
        .collect::<Result<VecDeque<_>, AgenticError>>()?;
    for call in calls.iter().filter(|call| call.provider.is_none()) {
        let Some(spec) = routes::route_spec(&call.call.operation) else {
            continue;
        };
        acacia_editor_protocol::agentic::request(&call.call.operation, call.call.args.clone())
            .and_then(|request| routes::validate_argument_types(spec, &request.arguments))
            .map_err(|error| AgenticError::new("invalid_arguments", error))?;
    }
    if atomic {
        if let Some(call) = calls.iter().find(|call| {
            call.provider.is_none()
                && !routes::route_spec(&call.call.operation).is_some_and(|spec| spec.rolls_back())
        }) {
            return Err(AgenticError::new(
                "not_atomic",
                format!(
                    "{} cannot be undone, so an atomic batch cannot run it",
                    call.call.operation
                ),
            ));
        }
    }
    let mut jobs = services.agentic_jobs.borrow_mut();
    if jobs.runs.values().filter(|run| !run.terminal()).count() >= MAX_PENDING
        && !calls
            .iter()
            .all(|call| call.call.operation == "jobs.cancel")
    {
        return Err(AgenticError::new(
            "busy",
            "Too many pending invocations; observe or cancel existing jobs",
        ));
    }
    for (id, label) in jobs.trim(1)? {
        services.agentic_board.forget(&label);
        services
            .session()
            .borrow_mut()
            .forget_finished_job(id, &label);
    }
    jobs.next += 1;
    let sequence = jobs.next;
    let id = format!("{}:{sequence}", services.agentic_board.events().id());
    let panel_id = services.session().borrow_mut().enqueue_job_request(
        EditorJobRequest::new(EditorJobKind::Custom("Agentic".into()), &id)
            .with_operation(EditorJobOperation::Background),
    );
    services.session().borrow_mut().start_job(panel_id);
    let mut run = Run {
        id,
        panel_id,
        project: services.project_root(),
        calls,
        pending: None,
        following: None,
        following_cancelled: false,
        results: Vec::new(),
        batch,
        atomic,
        expect_revision,
        max_bytes,
        retained_bytes: 0,
        text_bytes: 0,
        status: AgenticJobStatus::Queued,
        cancel: false,
        cancelled_at: None,
        abandon: false,
        result: None,
    };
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
    // At most one batch step per job per tick, with no session/registry borrow
    // held across user callbacks. Awaiting a tool never blocks the owner loop.
    for key in keys {
        let Some(mut run) = services.agentic_jobs.borrow_mut().runs.remove(&key) else {
            continue;
        };
        services
            .agentic_project
            .borrow_mut()
            .clone_from(&run.project);
        advance(services, metrics, &mut run);
        let posted = run.posted();
        services.agentic_board.post(posted, run.project.as_deref());
        services.agentic_jobs.borrow_mut().runs.insert(key, run);
    }
    if let Ok(forgotten) = services.agentic_jobs.borrow_mut().trim(0) {
        if !forgotten.is_empty() {
            let mut session = services.session().borrow_mut();
            for (id, label) in forgotten {
                services.agentic_board.forget(&label);
                session.forget_finished_job(id, &label);
            }
            session.publish_snapshot();
        }
    }
}

fn advance(services: &EditorServices, metrics: EditorSurfaceMetrics, run: &mut Run) {
    if services.agentic_stopping() || services.agentic_board.cancel_requested(&run.id) {
        run.cancel = true;
    }
    let panel = services
        .session()
        .borrow()
        .jobs()
        .into_iter()
        .find(|job| job.id == run.panel_id && job.label == run.id);
    let same_project = run.project == services.project_root() && panel.is_some();
    if panel.is_some_and(|job| job.status == EditorJobStatus::Cancelled) {
        run.cancel = true;
    }
    if !same_project {
        run.cancel = true;
    }
    if services.extension_reload_pending() {
        // A reload waits only for handlers in flight, so those are told to stop
        // and a run between steps holds still: its next step may need the
        // reloaded code.
        if run.pending.is_some() {
            run.cancel = true;
        } else if run.following.is_none() && !run.cancel {
            return;
        }
    }
    if run.cancel {
        run.cancelled_at.get_or_insert_with(Instant::now);
    }
    run.status = AgenticJobStatus::Running;
    let result = if let Some(job) = run.following {
        let Some(outcome) = follow_job(services, run, job) else {
            return;
        };
        run.following = None;
        outcome
    } else if let Some(call) = run.pending.take() {
        let result = poll_provider(services, run, &call, false);
        match result {
            Ok(AgenticInvocation::Pending) => {
                run.pending = Some(call);
                return;
            }
            Ok(AgenticInvocation::Complete { outcome }) => outcome,
            Err(error) => AgenticOutcome::Failure { error },
        }
    } else if run.cancel {
        AgenticOutcome::Failure {
            error: AgenticError::new("cancelled", "Invocation cancelled before its next step"),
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
            let result = services
                .agentic_board
                .timed(Some(&run.id), &call.call.operation, || {
                    native_call(services, metrics, &call.call)
                });
            run.following = result
                .as_ref()
                .ok()
                .and_then(|value| started_job(&call.call.operation, value));
            if run.following.is_some() {
                return;
            }
            Ok(AgenticInvocation::Complete {
                outcome: AgenticOutcome::from(result),
            })
        };
        match outcome {
            Ok(AgenticInvocation::Pending) => {
                run.pending = Some(call);
                return;
            }
            Ok(AgenticInvocation::Complete { outcome }) => outcome,
            Err(error) => AgenticOutcome::Failure { error },
        }
    } else {
        return;
    };
    let error = match &result {
        AgenticOutcome::Failure { error } => Some(error.clone()),
        _ => None,
    };
    let same_project = run.project == services.project_root()
        && services
            .session()
            .borrow()
            .jobs()
            .iter()
            .any(|job| job.id == run.panel_id && job.label == run.id);
    let value = json!(result);
    // Bound each retained step and the combined result; large batches cannot
    // accumulate an unbounded set of image or JSON payloads while awaiting.
    let other_bytes = services.agentic_jobs.borrow().retained_bytes();
    let available = (MAX_RETAINED_BYTES - OUTCOME_RESERVE)
        .saturating_sub(other_bytes + run.retained_bytes)
        .min(MAX_RESULT_BYTES.saturating_sub(run.retained_bytes))
        .max(256);
    let part = run.results.len() as u64 + 1;
    let value = super::output::bounded_to(
        value,
        run.max_bytes.saturating_sub(run.text_bytes).max(128),
        available,
        &mut |text| {
            services
                .agentic_board
                .spill(&run.id, part, text, run.project.as_deref())
        },
    );
    run.text_bytes += super::output::text_bytes(&value);
    run.retained_bytes += value.to_string().len();
    run.results.push(value);
    services.agentic_board.events().push(
        "operation.completed",
        json!({"jobId":run.id,"step":run.results.len(),"success":error.is_none()}),
    );
    if error.is_some() || run.calls.is_empty() || run.cancel {
        let abandoned = error
            .as_ref()
            .is_some_and(|error| error.code == "abandoned");
        let cancelled = error
            .as_ref()
            .is_some_and(|error| error.code == "cancelled")
            || (error.is_none() && run.cancel && !run.calls.is_empty());
        run.status = if abandoned {
            AgenticJobStatus::Abandoned
        } else if cancelled {
            AgenticJobStatus::Cancelled
        } else if error.is_some() {
            AgenticJobStatus::Failed
        } else {
            AgenticJobStatus::Succeeded
        };
        let value = if run.batch {
            super::output::batch(
                json!({"results":std::mem::take(&mut run.results),"stoppedOnError":error.is_some()}),
                run.max_bytes,
                // Part 0 is the batch as a whole; its steps count from 1.
                &mut |text| {
                    services
                        .agentic_board
                        .spill(&run.id, 0, text, run.project.as_deref())
                },
            )
        } else {
            run.results.pop().unwrap_or(Value::Null)
        };
        // Individual outcomes are already bounded, including images.
        run.retained_bytes = value.to_string().len();
        run.result = Some(value);
        if same_project {
            let mut session = services.session().borrow_mut();
            match run.status {
                AgenticJobStatus::Cancelled => {
                    session.cancel_job(run.panel_id);
                }
                AgenticJobStatus::Abandoned => {
                    session.cancel_job(run.panel_id);
                    session.push_console_entry(acacia_editor::state::ConsoleEntry::warn(
                        format!(
                            "Invocation {} ignored cancellation and was abandoned; its work may still be running.",
                            run.id
                        ),
                        "agentic",
                    ));
                }
                AgenticJobStatus::Failed => {
                    session.fail_job(
                        run.panel_id,
                        EditorCommandErrorKind::State,
                        error.map(|error| error.to_string()).unwrap_or_default(),
                    );
                }
                _ => {
                    session.complete_job(run.panel_id, "Invocation completed");
                }
            }
        }
        services
            .agentic_board
            .events()
            .push("job.completed", json!({"jobId":run.id,"status":run.status}));
    } else if same_project {
        let total = run.results.len() + run.calls.len();
        services.session().borrow_mut().update_job_progress(
            run.panel_id,
            (100 * run.results.len() / total) as u8,
            "Running batch",
        );
    }
    services.session().borrow_mut().publish_snapshot();
}

/// What stops a run that named the revision its edit is based on, once.
fn revision_conflict(services: &EditorServices, run: &mut Run) -> Option<AgenticError> {
    let expected = run.expect_revision.take()?;
    let snapshot = services.session().borrow().snapshot();
    let mut events = services.agentic_board.events();
    events.sample(&snapshot);
    let current = events.world_revision();
    (current != expected).then(|| {
        AgenticError::new(
            "conflict",
            format!("The world is at revision {current}, not {expected}; read it again first"),
        )
    })
}

/// Run every step now, inside one undo step, so nothing else runs between them
/// and one undo takes them all back when a step fails.
fn run_atomic(
    services: &EditorServices,
    metrics: EditorSurfaceMetrics,
    run: &mut Run,
) -> AgenticOutcome {
    let calls = std::mem::take(&mut run.calls);
    let (head, depth, scope) = {
        let mut session = services.session().borrow_mut();
        let depth = session.operation_scope_depth();
        if session.play_session_state().is_active() || depth > 0 {
            return AgenticOutcome::Failure {
                error: AgenticError::new(
                    "not_atomic",
                    "Nothing can be undone during Play or inside an open undo operation scope",
                ),
            };
        }
        (
            session.undo_history_head().0,
            depth,
            session.begin_operation_scope("Agentic batch"),
        )
    };
    services.agentic_atomic.set(true);
    let mut results = Vec::with_capacity(calls.len());
    let mut failure = None;
    for (index, call) in calls.iter().enumerate() {
        match atomic_step(services, metrics, run, call) {
            AgenticOutcome::Failure { error } => {
                failure = Some(AgenticError::new(
                    error.code,
                    format!(
                        "Step {} ({}) failed: {}",
                        index + 1,
                        call.call.operation,
                        error.message
                    ),
                ));
                break;
            }
            success => results.push(json!(success)),
        }
    }
    services.agentic_atomic.set(false);
    {
        let mut session = services.session().borrow_mut();
        session.close_operation_scopes(depth + 1, "its atomic batch ended");
        session.end_operation_scope(scope);
    }
    let Some(failure) = failure else {
        return AgenticOutcome::Success {
            value: json!({"results":results}),
        };
    };
    AgenticOutcome::Failure {
        error: match roll_back(services, metrics, head) {
            Ok(()) => AgenticError::new(
                failure.code,
                format!("{} The batch was rolled back.", failure.message),
            ),
            Err(reason) => AgenticError::new(
                "rollback_failed",
                format!(
                    "{} Rolling back failed too, so the earlier steps remain: {reason}",
                    failure.message
                ),
            ),
        },
    }
}

fn atomic_step(
    services: &EditorServices,
    metrics: EditorSurfaceMetrics,
    run: &Run,
    call: &Call,
) -> AgenticOutcome {
    let Some(owner) = call.provider else {
        return AgenticOutcome::from(services.agentic_board.timed(
            Some(&run.id),
            &call.call.operation,
            || native_call(services, metrics, &call.call),
        ));
    };
    match poll_provider(services, run, call, true) {
        Ok(AgenticInvocation::Complete { outcome }) => outcome,
        Err(error) => AgenticOutcome::Failure { error },
        // Other work could run while this waited, and nothing it did later could
        // be taken back.
        Ok(AgenticInvocation::Pending) => {
            let _ =
                provider(services, owner).invoke(&AgenticRequest::Abandon { id: run.id.clone() });
            AgenticOutcome::Failure {
                error: AgenticError::new(
                    "not_atomic",
                    "The tool awaited, and an atomic batch runs in one tick",
                ),
            }
        }
    }
}

/// Undo back to `head`, the step before the batch. What it undoes stays on the
/// redo stack, as with any undo.
fn roll_back(
    services: &EditorServices,
    metrics: EditorSurfaceMetrics,
    head: Option<acacia_editor::EditorTransactionId>,
) -> Result<(), String> {
    if services.session().borrow().undo_history_head().0 == head {
        return Ok(());
    }
    let undo = acacia_editor_protocol::EditorHostRequest::new(routes::api::UNDO_EDITOR_UNDO_UNDO);
    let response = services.dispatch(&acacia_editor::host::EditorHost, metrics, &undo);
    if let Some(error) = response.error {
        return Err(error.message);
    }
    if services.session().borrow().undo_history_head().0 != head {
        return Err("The undo history no longer leads back to before the batch".into());
    }
    Ok(())
}

/// The job a step of `operation` left running, when its route answers with one.
/// A null id means the work is already over.
fn started_job(operation: &str, value: &Value) -> Option<EditorJobId> {
    let spec = routes::route_spec(operation)?;
    if spec.kind != routes::RouteKind::Job {
        return None;
    }
    value["jobId"].as_u64().map(EditorJobId::from_u64)
}

/// How the followed job ended, once it has. A cancelled run cancels the job
/// once and then waits for it like any other: it may take time to stop.
fn follow_job(services: &EditorServices, run: &mut Run, id: EditorJobId) -> Option<AgenticOutcome> {
    let Some(job) = services.session().borrow().job(id) else {
        return Some(AgenticOutcome::Failure {
            error: AgenticError::new(
                "job_lost",
                "The session no longer holds the job this step started",
            ),
        });
    };
    match job.status {
        EditorJobStatus::Queued | EditorJobStatus::Running => {
            if run.abandon_due() {
                return Some(AgenticOutcome::Failure {
                    error: AgenticError::new(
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
        EditorJobStatus::Succeeded => {
            let mut value = json!({"jobId":id.as_u64(),"message":job.message});
            if let Some(result) = job.result {
                value["result"] = result;
            }
            Some(AgenticOutcome::Success { value })
        }
        EditorJobStatus::Failed => Some(AgenticOutcome::Failure {
            error: AgenticError::new(
                job.error_kind
                    .map_or_else(|| "Failed".into(), |kind| format!("{kind:?}")),
                job.message,
            ),
        }),
        EditorJobStatus::Cancelled => Some(AgenticOutcome::Failure {
            error: AgenticError::new("cancelled", job.message),
        }),
    }
}

fn poll_provider(
    services: &EditorServices,
    run: &Run,
    call: &Call,
    start: bool,
) -> Result<AgenticInvocation, AgenticError> {
    let owner = call
        .provider
        .ok_or_else(|| AgenticError::new("invalid_provider", "Invocation provider is missing"))?;
    let id = run.id.clone();
    let request = if start {
        AgenticRequest::Start {
            id,
            call: call.call.clone(),
        }
    } else if run.abandon_due() {
        AgenticRequest::Abandon { id }
    } else if run.cancel {
        AgenticRequest::Cancel { id }
    } else {
        AgenticRequest::Poll { id }
    };
    services
        .agentic_board
        .timed(Some(&run.id), &call.call.operation, || {
            provider(services, owner).invoke(&request)
        })
}

fn native_call(
    services: &EditorServices,
    metrics: EditorSurfaceMetrics,
    call: &AgenticCall,
) -> Result<Value, AgenticError> {
    if call.operation == "jobs.cancel" {
        return cancel_call(
            &services.agentic_board,
            call.args.clone(),
            services.project_root().as_deref(),
        );
    }
    if call.operation == "session.status" {
        return Ok(services
            .agentic_board
            .status(&services.session().borrow().snapshot()));
    }
    if call.operation == "jobs.artifact" {
        return super::job_store::read_artifact(
            services.project_root().as_deref(),
            call.args.clone(),
        );
    }
    let request = acacia_editor_protocol::agentic::request(&call.operation, call.args.clone())
        .map_err(|error| AgenticError::new("invalid_arguments", error))?;
    let response = services.dispatch(&acacia_editor::host::EditorHost, metrics, &request);
    match response.error {
        Some(error) => Err(AgenticError::new(
            format!("{:?}", error.kind),
            error.message,
        )),
        None => serde_json::to_value(response.value)
            .map_err(|error| AgenticError::new("invalid_result", error.to_string())),
    }
}
