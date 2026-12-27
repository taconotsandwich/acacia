use super::samples::Samples;
use acacia_editor::{
    session::{EditorJobStatus, ScriptReloadState},
    state::{EditorPanelSnapshot, PublishedSnapshot},
};
use acacia_editor_protocol::{agentic::SessionTarget, jobs::board::JobBoard};
use serde_json::{Value, json};
use std::{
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

/// What a session shows other threads, so they can ask about it while the
/// session thread is busy. The session thread posts each run after each step; a
/// cancellation set here reaches the run at its next step.
#[derive(Debug, Default)]
pub(crate) struct Board {
    headless: AtomicBool,
    /// Someone asked for the editor to close.
    close_requested: AtomicBool,
    /// The session thread has stopped serving.
    stopped: AtomicBool,
    /// Whether the last sampled snapshot or job board had active work.
    busy: AtomicBool,
    /// The runs and the events of the session.
    pub(crate) jobs: JobBoard,
    samples: Mutex<Samples>,
    last_request: Mutex<Option<Instant>>,
    host_waker: Mutex<Option<std::task::Waker>>,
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
        self.close_requested.store(true, Ordering::SeqCst);
        if self.stop_requested() {
            self.wake_host();
        }
    }

    /// Whether this headless editor was asked to close. Nobody is there to ask
    /// about it, so it takes no more work from then on.
    pub(crate) fn closing(&self) -> bool {
        self.headless() && self.close_requested.load(Ordering::SeqCst)
    }

    /// Whether a headless host waiting for this session to finish should stop.
    pub(crate) fn stop_requested(&self) -> bool {
        self.stopped.load(Ordering::SeqCst) || (self.closing() && !self.jobs.has_unfinished())
    }

    pub(crate) fn mark_stopped(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.wake_host();
    }

    pub(crate) fn set_host_waker(&self, waker: std::task::Waker) {
        {
            *self.host_waker.lock().unwrap_or_else(PoisonError::into_inner) = Some(waker.clone());
        }
        if self.stop_requested() {
            waker.wake();
        }
    }

    pub(crate) fn wake_host(&self) {
        let waker = self.host_waker.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// Whether a request for the editor's window to close waits to be taken.
    pub(crate) fn window_close_waits(&self) -> bool {
        !self.headless() && self.close_requested.load(Ordering::Relaxed)
    }

    /// Whether the editor's window was asked to close since the last call.
    pub(crate) fn take_window_close(&self) -> bool {
        !self.headless() && self.close_requested.swap(false, Ordering::Relaxed)
    }

    fn samples(&self) -> MutexGuard<'_, Samples> {
        self.samples.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Tell the events what the session published since the last look, and
    /// answer the revision the world is at. A look at the publish it last saw
    /// compares nothing: that snapshot is the one the events were told from.
    pub(crate) fn sample(&self, published: &PublishedSnapshot) -> u64 {
        let now_busy = active_jobs(&published.snapshot) > 0 || self.jobs.has_unfinished();
        let was_busy = self.busy.swap(now_busy, Ordering::Relaxed);
        if now_busy || was_busy {
            self.touch();
        }
        let mut samples = self.samples();
        if samples.version != published.version {
            samples.version = published.version;
            samples.take(&published.snapshot, &mut self.jobs.events());
        }
        samples.world_revision
    }

    /// Run `operation` on the session thread, reporting it when it holds the
    /// thread too long, so an agent can tell which call stalled the session.
    pub(crate) fn timed<T>(&self, job: Option<&str>, operation: &str, run: impl FnOnce() -> T) -> T {
        let started = now();
        let value = run();
        let elapsed = now().duration_since(started);
        if elapsed >= SLOW_OPERATION {
            self.jobs.events().push(
                "operation.slow",
                json!({"jobId":job,"operation":operation,"elapsedMs":elapsed.as_millis() as u64}),
            );
        }
        value
    }

    fn mode(&self) -> &'static str {
        if self.headless() { "headless" } else { "live" }
    }

    pub(crate) fn session_id(&self) -> String {
        self.jobs.events().id().to_owned()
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
        let samples = self.samples();
        json!({
            "session":self.session_id(),
            "mode":self.mode(),
            "pid":std::process::id(),
            "project":project_open.then_some(&snapshot.project_path),
            "ready":project_open && scripts_settled && active_jobs == 0,
            "projectOpen":project_open,
            "play":format!("{:?}",snapshot.play_session_state),
            "scripts":format!("{:?}",snapshot.script_reload_state),
            "activeJobs":active_jobs,
            "dirty":snapshot.is_project_dirty,
            "worldRevision":samples.world_revision,
            "assetsRevision":samples.assets_revision
        })
    }

    /// A client asked for something, so the session is in use.
    pub(crate) fn touch(&self) {
        *self.last_request.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    }

    /// How long the session has gone with no request and no work under way,
    /// counted from when it was first asked if it has never had either.
    pub(crate) fn idle_for(&self, snapshot: &EditorPanelSnapshot) -> Duration {
        let busy = active_jobs(snapshot) > 0 || self.jobs.has_unfinished();
        let mut last = self.last_request.lock().unwrap_or_else(PoisonError::into_inner);
        if busy {
            *last = Some(Instant::now());
        }
        last.get_or_insert_with(Instant::now).elapsed()
    }

    pub(super) fn validate_target(&self, project: Option<&Path>, target: &SessionTarget) -> Result<(), String> {
        if target.session != self.jobs.events().id() {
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
