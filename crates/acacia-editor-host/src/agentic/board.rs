use super::Events;
use acacia_editor_protocol::agentic::{AgenticJob, ObserveArguments, SessionTarget};
use acacia_scripting_tools::AgenticError;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, MutexGuard, PoisonError,
    },
    time::{Duration, Instant},
};

/// How long one operation may hold the session thread before it is reported. A
/// tenth of a second is a hitch anyone working in the editor can see.
const SLOW_OPERATION: Duration = Duration::from_millis(100);

/// What a session shows other threads about its invocations, so they can be
/// observed and cancelled while the session thread is busy. The session thread
/// posts each run after each step; a cancellation set here reaches the run at
/// its next step.
#[derive(Debug, Default)]
pub(crate) struct Board {
    headless: AtomicBool,
    events: Mutex<Events>,
    jobs: Mutex<BTreeMap<String, AgenticJob>>,
}

impl Board {
    pub(crate) fn set_headless(&self, headless: bool) {
        self.headless.store(headless, Ordering::Relaxed);
    }

    pub(crate) fn headless(&self) -> bool {
        self.headless.load(Ordering::Relaxed)
    }

    pub(crate) fn events(&self) -> MutexGuard<'_, Events> {
        self.events.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Run `operation` on the session thread, reporting it when it holds the
    /// thread too long, so an agent can tell which call stalled the session.
    pub(crate) fn timed<T>(
        &self,
        job: Option<&str>,
        operation: &str,
        run: impl FnOnce() -> T,
    ) -> T {
        let started = Instant::now();
        let value = run();
        let elapsed = started.elapsed();
        if elapsed >= SLOW_OPERATION {
            self.events().push(
                "operation.slow",
                json!({"jobId":job,"operation":operation,"elapsedMs":elapsed.as_millis() as u64}),
            );
        }
        value
    }

    fn jobs(&self) -> MutexGuard<'_, BTreeMap<String, AgenticJob>> {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Show `job` as it stands now, keeping a cancellation another thread set
    /// and a result posted earlier.
    pub(super) fn post(&self, job: AgenticJob) {
        let mut jobs = self.jobs();
        match jobs.get_mut(&job.job_id) {
            Some(posted) => {
                posted.status = job.status;
                posted.cancellation_requested |= job.cancellation_requested;
                if job.result.is_some() {
                    posted.result = job.result;
                }
            }
            None => {
                jobs.insert(job.job_id.clone(), job);
            }
        }
    }

    pub(super) fn forget(&self, id: &str) {
        self.jobs().remove(id);
    }

    pub(super) fn cancel_requested(&self, id: &str) -> bool {
        self.jobs()
            .get(id)
            .is_some_and(|job| job.cancellation_requested)
    }

    /// Ask for a job to stop. Answers with the job's state: it stops at its next
    /// step, so a caller observes it until terminal.
    pub(super) fn cancel(&self, id: &str) -> Result<Value, AgenticError> {
        let mut jobs = self.jobs();
        let job = jobs.get_mut(id).ok_or_else(|| {
            AgenticError::new("missing_job", "This session no longer retains that job")
        })?;
        if !job.status.is_terminal() {
            job.cancellation_requested = true;
        }
        Ok(json!(job))
    }

    pub(super) fn observe(&self, args: ObserveArguments) -> Result<Value, AgenticError> {
        let job = args
            .job_id
            .as_deref()
            .map(|id| {
                self.jobs().get(id).map(|job| json!(job)).ok_or_else(|| {
                    AgenticError::new(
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
        if self.headless() {
            "headless"
        } else {
            "live"
        }
    }

    pub(super) fn session(&self, project: Option<PathBuf>) -> Value {
        json!({
            "mode":self.mode(),
            "project":project,
            "session":self.events().id(),
            "pid":std::process::id()
        })
    }

    pub(super) fn validate_target(
        &self,
        project: Option<&Path>,
        target: &SessionTarget,
    ) -> Result<(), String> {
        if target.session != self.events().id() || target.mode != self.mode() {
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
