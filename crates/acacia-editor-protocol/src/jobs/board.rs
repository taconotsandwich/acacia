//! The jobs of one session, for every thread that asks about them.

use super::{Job, JobId, JobStatus, JobStore, events::EventLog};
use crate::agentic::{MAX_MESSAGE_BYTES, ObserveArguments};
use acacia_scripting_tools::RouteError;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io,
    path::Path,
    sync::{Mutex, MutexGuard, PoisonError},
};

/// How many jobs a session keeps, those that are over among them.
pub const MAX_JOBS: usize = 128;

/// How many jobs of a session may be unfinished.
pub const MAX_PENDING: usize = 64;

/// The memory the results of a session's jobs may take.
pub const MAX_RETAINED_BYTES: usize = MAX_MESSAGE_BYTES * 2;

/// Why a session takes no more jobs.
pub fn busy() -> RouteError {
    RouteError::new("busy", "Too many pending invocations; observe or cancel existing jobs")
}

/// What a session shows of its jobs, so they can be observed and cancelled while
/// they run. Whoever runs a job posts it as it changes, and looks here whether to
/// stop. A job made in a project is recorded there as well.
///
/// Who holds one of the locks takes only those below it: a job stays locked
/// while its record is written, and never the other way around.
#[derive(Debug, Default)]
pub struct JobBoard {
    jobs: Mutex<BTreeMap<JobId, Job>>,
    records: Mutex<Records>,
    events: Mutex<EventLog>,
}

/// Where the records of the jobs go.
#[derive(Debug, Default)]
enum Records {
    #[default]
    Unopened,
    In(JobStore),
    /// The session is at its end, and records nothing more.
    Closed,
}

impl JobBoard {
    /// The events of the session. The guard holds up everyone who tells or
    /// reads one, so it is not kept.
    pub fn events(&self) -> MutexGuard<'_, EventLog> {
        self.events.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether `name`, a job's id or a cursor, is one this session gave.
    pub fn gave(&self, name: &str) -> bool {
        name.rsplit_once(':')
            .is_some_and(|(session, _)| session == self.events().id())
    }

    fn jobs(&self) -> MutexGuard<'_, BTreeMap<JobId, Job>> {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn records(&self) -> MutexGuard<'_, Records> {
        self.records.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Show `job` as it stands now, keeping a cancellation another thread set
    /// and a result posted earlier, and record it in `project` when it changed.
    /// Progress alone is shown and not recorded: it is worth no disk write.
    ///
    /// The jobs stay locked until the record is written: whoever reads an end
    /// here finds it on disk too, and a cancellation from another thread never
    /// writes an older state over it.
    pub fn post(&self, job: Job, project: Option<&Path>) {
        let mut jobs = self.jobs();
        let id = job.job_id.clone();
        if show(&mut jobs, job)
            && let Some(job) = jobs.get(&id)
        {
            self.write(job, project);
        }
    }

    /// Run `use_store` on the store serving `project`, opening it when needed.
    /// `None` once the records are closed.
    fn with_store<T>(
        &self,
        project: &Path,
        use_store: impl FnOnce(&JobStore) -> io::Result<T>,
    ) -> io::Result<Option<T>> {
        let mut records = self.records();
        let store = match &*records {
            Records::Closed => return Ok(None),
            Records::In(store) if store.serves(project) => store,
            _ => {
                let opened = JobStore::open(project, self.events().id())?;
                *records = Records::In(opened);
                let Records::In(store) = &*records else { return Ok(None) };
                store
            }
        };
        use_store(store).map(Some)
    }

    /// Make the place where `project` keeps the records of this session.
    pub fn open_records(&self, project: &Path) -> io::Result<()> {
        self.with_store(project, |_| Ok(())).map(|_| ())
    }

    /// Record nothing more, as a session does that ends before its jobs: whatever
    /// becomes of one that is not over by now, it reads interrupted.
    pub fn close_records(&self) {
        *self.records() = Records::Closed;
    }

    /// Record `id` in `project` as it is shown, over what its record says.
    pub fn record(&self, id: &str, project: Option<&Path>) {
        if let Some(job) = self.jobs().get(id) {
            self.write(job, project);
        }
    }

    /// Write the record of `job`, one the caller keeps locked, so of two threads
    /// that record a job the later writes the newer. Losing a record costs a
    /// later reader the answer, and no more, so the work carries on whatever the
    /// disk says.
    fn write(&self, job: &Job, project: Option<&Path>) {
        let Some(project) = project else {
            return;
        };
        if let Err(error) = self.with_store(project, |store| store.write(job)) {
            tracing::warn!(%error, job = %job.job_id, "Cannot record a job");
        }
    }

    /// Keep the whole of a result too large to hand back, when the project can.
    pub fn spill(&self, job: &str, part: u64, text: &str, project: Option<&Path>) -> Option<String> {
        self.with_store(project?, |store| store.write_artifact(job, part, text))
            .inspect_err(|error| tracing::warn!(%error, job, "Cannot keep the whole of a job's result"))
            .ok()?
    }

    pub fn forget(&self, id: &str) {
        self.jobs().remove(id);
        if let Records::In(store) = &*self.records() {
            store.remove(id);
        }
    }

    /// Tell that `job` got further.
    pub fn progressed(&self, job: &str, progress_percent: u8, message: &str) {
        self.events().push(
            "job.progress",
            json!({"jobId":job,"progressPercent":progress_percent,"message":message}),
        );
    }

    /// Tell that `step`, counted from 1, of `job` is over.
    pub fn step_ended(&self, job: &str, step: usize, success: bool) {
        self.events().push(
            "operation.completed",
            json!({"jobId":job,"step":step,"success":success}),
        );
    }

    /// Tell that `job` is over. Whoever this wakes reads the job, so its end is
    /// posted by now.
    pub fn ended(&self, job: &str, status: JobStatus) {
        self.events()
            .push("job.completed", json!({"jobId":job,"status":status}));
    }

    /// The job `id` as it stands now.
    pub fn job(&self, id: &str) -> Option<Job> {
        self.jobs().get(id).cloned()
    }

    /// Whether a job is not over.
    pub fn has_unfinished(&self) -> bool {
        self.jobs().values().any(|job| !job.status.is_terminal())
    }

    pub fn cancel_requested(&self, id: &str) -> bool {
        self.jobs().get(id).is_some_and(|job| job.cancellation_requested)
    }

    /// Ask for a job to stop. Answers with the job's state: it stops at its next
    /// step, so a caller observes it until terminal. A job another session left
    /// in `project` is only reported.
    pub fn cancel(&self, id: &str, project: Option<&Path>) -> Result<Value, RouteError> {
        if let Some(job) = self.jobs().get_mut(id) {
            if !job.status.is_terminal() && !job.cancellation_requested {
                job.cancellation_requested = true;
                self.write(job, project);
            }
            return Ok(json!(job));
        }
        project
            .and_then(|project| JobStore::read(project, id))
            .map(|job| json!(job))
            .ok_or_else(|| RouteError::new("missing_job", "This session no longer retains that job"))
    }

    /// One look at the events and at the job `args` name, one that another
    /// session left in `project` among them.
    pub fn observe(&self, args: ObserveArguments, project: Option<&Path>) -> Result<Value, RouteError> {
        let job = args
            .job_id
            .as_deref()
            .map(|id| {
                self.job(id)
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
}

/// Show `job` among `jobs`, and answer whether that is more than progress.
fn show(jobs: &mut BTreeMap<JobId, Job>, job: Job) -> bool {
    let Some(posted) = jobs.get_mut(&job.job_id) else {
        jobs.insert(job.job_id.clone(), job);
        return true;
    };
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
    changed
}

#[cfg(test)]
#[path = "../tests/jobs/board.rs"]
mod tests;
