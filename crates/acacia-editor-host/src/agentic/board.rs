use super::Events;
use acacia_editor::{
    session::{EditorJobStatus, ScriptReloadState},
    state::EditorPanelSnapshot,
};
use acacia_editor_protocol::{
    agentic::{ObserveArguments, SessionTarget},
    jobs::{Job, JobId, JobStore},
};
use acacia_scripting_tools::RouteError;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// How long one operation may hold the session thread before it is reported. A
/// tenth of a second is a hitch anyone working in the editor can see.
const SLOW_OPERATION: Duration = Duration::from_millis(100);

/// The clock the session thread's operations are timed by. A test can drive it by
/// hand, so whether an operation counts as slow does not hang on how loaded the
/// machine running the test is.
fn now() -> Instant {
    #[cfg(test)]
    if let Some(now) = TEST_CLOCK.get() {
        return now;
    }
    Instant::now()
}

#[cfg(test)]
thread_local! {
    /// The time a test set on this thread's clock, when the test drives it.
    pub(super) static TEST_CLOCK: std::cell::Cell<Option<Instant>> =
        const { std::cell::Cell::new(None) };
}

/// What a session shows other threads about its invocations, so they can be
/// observed and cancelled while the session thread is busy. The session thread
/// posts each run after each step; a cancellation set here reaches the run at
/// its next step.
#[derive(Debug, Default)]
pub(crate) struct Board {
    headless: AtomicBool,
    /// Someone asked for the editor to close.
    close_requested: AtomicBool,
    events: Mutex<Events>,
    jobs: Mutex<BTreeMap<JobId, Job>>,
    store: Mutex<Option<JobStore>>,
    last_request: Mutex<Option<Instant>>,
}

/// The builds, imports and bakes under way. A run with other steps does not count
/// here: it holds nothing back, and the board shows it.
fn active_jobs(snapshot: &EditorPanelSnapshot) -> usize {
    snapshot
        .jobs
        .iter()
        .filter(|job| matches!(job.status, EditorJobStatus::Queued | EditorJobStatus::Running))
        .count()
}

impl Board {
    pub(crate) fn set_headless(&self, headless: bool) {
        self.headless.store(headless, Ordering::Relaxed);
    }

    pub(crate) fn headless(&self) -> bool {
        self.headless.load(Ordering::Relaxed)
    }

    pub(super) fn request_close(&self) {
        self.close_requested.store(true, Ordering::Relaxed);
    }

    /// Whether this headless editor was asked to close. Nobody is there to ask
    /// about it, so it takes no more work from then on.
    pub(crate) fn closing(&self) -> bool {
        self.headless() && self.close_requested.load(Ordering::Relaxed)
    }

    /// Whether the editor's window was asked to close since the last call.
    pub(crate) fn take_window_close(&self) -> bool {
        !self.headless() && self.close_requested.swap(false, Ordering::Relaxed)
    }

    pub(crate) fn events(&self) -> MutexGuard<'_, Events> {
        self.events.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Run `operation` on the session thread, reporting it when it holds the
    /// thread too long, so an agent can tell which call stalled the session.
    pub(crate) fn timed<T>(&self, job: Option<&str>, operation: &str, run: impl FnOnce() -> T) -> T {
        let started = now();
        let value = run();
        let elapsed = now().duration_since(started);
        if elapsed >= SLOW_OPERATION {
            self.events().push(
                "operation.slow",
                json!({"jobId":job,"operation":operation,"elapsedMs":elapsed.as_millis() as u64}),
            );
        }
        value
    }

    fn jobs(&self) -> MutexGuard<'_, BTreeMap<JobId, Job>> {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Show `job` as it stands now, keeping a cancellation another thread set
    /// and a result posted earlier, and record it in `project` when it changed.
    /// Progress alone is shown and not recorded: it is worth no disk write.
    ///
    /// The board stays locked until the record is written: whoever reads an end
    /// here finds it on disk too, and a cancellation from another thread never
    /// writes an older state over it.
    pub(super) fn post(&self, job: Job, project: Option<&Path>) {
        let mut jobs = self.jobs();
        let changed = match jobs.get_mut(job.job_id.as_str()) {
            Some(posted) => {
                let changed = posted.status != job.status
                    || job.result.is_some()
                    || (job.cancellation_requested && !posted.cancellation_requested)
                    || (posted.started_at_ms.is_none() && job.started_at_ms.is_some())
                    || (posted.duration_ms != job.duration_ms && job.duration_ms.is_some());
                posted.status = job.status;
                posted.progress_percent = job.progress_percent;
                posted.message = job.message;
                posted.cancellation_requested |= job.cancellation_requested;
                if posted.queued_at_ms == 0 {
                    posted.queued_at_ms = job.queued_at_ms;
                }
                if posted.started_at_ms.is_none() {
                    posted.started_at_ms = job.started_at_ms;
                }
                if job.duration_ms.is_some() {
                    posted.duration_ms = job.duration_ms;
                }
                if job.result.is_some() {
                    posted.result = job.result;
                }
                changed.then(|| posted.clone())
            }
            None => {
                jobs.insert(job.job_id.clone(), job.clone());
                Some(job)
            }
        };
        if let Some(job) = changed {
            self.record(&job, project);
        }
    }

    /// Run `use_store` on the store serving `project`, opening it when needed.
    fn with_store<T>(
        &self,
        project: &Path,
        use_store: impl FnOnce(&JobStore) -> std::io::Result<T>,
    ) -> std::io::Result<T> {
        let mut store = self.store.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(store) = store.as_ref().filter(|store| store.serves(project)) {
            return use_store(store);
        }
        let opened = JobStore::open(project, self.events().id())?;
        let answer = use_store(&opened);
        *store = Some(opened);
        answer
    }

    /// Losing a record costs a later reader the answer, and no more, so the work
    /// carries on whatever the disk says.
    fn record(&self, job: &Job, project: Option<&Path>) {
        let Some(project) = project else {
            return;
        };
        if let Err(error) = self.with_store(project, |store| store.write(job)) {
            tracing::warn!(%error, job = %job.job_id, "Cannot record an editor job");
        }
    }

    /// Record `id` as it is shown, over what another process left in its record.
    pub(super) fn record_again(&self, id: &str, project: Option<&Path>) {
        let job = self.jobs().get(id).cloned();
        if let Some(job) = job {
            self.record(&job, project);
        }
    }

    /// Keep the whole of a result too large to hand back, when the project can.
    pub(super) fn spill(&self, job: &str, part: u64, text: &str, project: Option<&Path>) -> Option<String> {
        self.with_store(project?, |store| store.write_artifact(job, part, text))
            .inspect_err(|error| {
                tracing::warn!(%error, job, "Cannot keep the whole of an editor job's result");
            })
            .ok()
    }

    pub(super) fn forget(&self, id: &str) {
        self.jobs().remove(id);
        if let Some(store) = self.store.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
            store.remove(id);
        }
    }

    pub(super) fn cancel_requested(&self, id: &str) -> bool {
        self.jobs().get(id).is_some_and(|job| job.cancellation_requested)
    }

    /// Ask for a job to stop. Answers with the job's state: it stops at its next
    /// step, so a caller observes it until terminal. A job another session left
    /// in `project` is only reported.
    pub(super) fn cancel(&self, id: &str, project: Option<&Path>) -> Result<Value, RouteError> {
        if let Some(job) = self.jobs().get_mut(id) {
            if !job.status.is_terminal() && !job.cancellation_requested {
                job.cancellation_requested = true;
                self.record(job, project);
            }
            return Ok(json!(job));
        }
        project
            .and_then(|project| JobStore::read(project, id))
            .map(|job| json!(job))
            .ok_or_else(|| RouteError::new("missing_job", "This session no longer retains that job"))
    }

    pub(super) fn observe(&self, args: ObserveArguments, project: Option<&Path>) -> Result<Value, RouteError> {
        let job = args
            .job_id
            .as_deref()
            .map(|id| {
                self.jobs()
                    .get(id)
                    .cloned()
                    .or_else(|| project.and_then(|project| JobStore::read(project, id)))
                    .map(|job| json!(job))
                    .ok_or_else(|| {
                        RouteError::new(
                            "missing_job",
                            "This session no longer retains that job; it may have expired",
                        )
                    })
            })
            .transpose()?;
        let mut value = self.events().observe(args)?;
        if let Some(job) = job {
            value["job"] = job;
        }
        Ok(value)
    }

    fn mode(&self) -> &'static str {
        if self.headless() { "headless" } else { "live" }
    }

    pub(crate) fn session_id(&self) -> String {
        self.events().id().to_owned()
    }

    /// Which session this is, whether it can take work now, and what it is doing
    /// if not. An invocation already running does not count: it holds nothing
    /// back.
    pub(super) fn status(&self, snapshot: &EditorPanelSnapshot) -> Value {
        let active_jobs = active_jobs(snapshot);
        let scripts_settled = matches!(
            snapshot.script_reload_state,
            ScriptReloadState::Idle | ScriptReloadState::ReloadFailed
        );
        let project_open = !snapshot.project_path.is_empty();
        let events = self.events();
        json!({
            "session":events.id(),
            "mode":self.mode(),
            "pid":std::process::id(),
            "project":project_open.then_some(&snapshot.project_path),
            "ready":project_open && scripts_settled && active_jobs == 0,
            "projectOpen":project_open,
            "play":format!("{:?}",snapshot.play_session_state),
            "scripts":format!("{:?}",snapshot.script_reload_state),
            "activeJobs":active_jobs,
            "dirty":snapshot.is_project_dirty,
            "worldRevision":events.world_revision(),
            "assetsRevision":events.assets_revision()
        })
    }

    /// A client asked for something, so the session is in use.
    pub(crate) fn touch(&self) {
        *self.last_request.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    }

    /// How long the session has gone with no request and no work under way,
    /// counted from when it was first asked if it has never had either.
    pub(crate) fn idle_for(&self, snapshot: &EditorPanelSnapshot) -> Duration {
        let busy = active_jobs(snapshot) > 0 || self.jobs().values().any(|job| !job.status.is_terminal());
        let mut last = self.last_request.lock().unwrap_or_else(PoisonError::into_inner);
        if busy {
            *last = Some(Instant::now());
        }
        last.get_or_insert_with(Instant::now).elapsed()
    }

    pub(super) fn validate_target(&self, project: Option<&Path>, target: &SessionTarget) -> Result<(), String> {
        if target.session != self.events().id() {
            return Err("The selected editor session changed; reconnect explicitly".into());
        }
        if let Some(expected) = &target.project {
            let actual = project.ok_or("The selected session has no open project")?;
            if expected.canonicalize().map_err(|error| error.to_string())?
                != actual.canonicalize().map_err(|error| error.to_string())?
            {
                return Err("The selected editor session has a different project open".into());
            }
        }
        Ok(())
    }
}
