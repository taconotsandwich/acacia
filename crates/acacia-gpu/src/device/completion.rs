use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};

use acacia_rhi::{PollMode, RhiDevice, RhiError, SubmissionId};

use super::GpuDevice;
use crate::error::GpuError;

#[derive(Default)]
struct Progress {
    completed: AtomicU64,
    failed: AtomicBool,
    error: Mutex<Option<String>>,
}

impl Progress {
    fn record(&self, completed: Option<SubmissionId>) {
        if let Some(completed) = completed {
            self.completed.fetch_max(completed.get(), Ordering::Release);
        }
    }

    fn fail(&self, error: String) {
        let mut first = self.error.lock().unwrap();
        if first.is_none() {
            *first = Some(error);
        }
        self.failed.store(true, Ordering::Release);
    }

    fn latest(&self) -> Result<Option<SubmissionId>, GpuError> {
        if self.failed.load(Ordering::Acquire) {
            return Err(GpuError::Command(
                self.error.lock().unwrap().as_ref().unwrap().clone(),
            ));
        }
        Ok(SubmissionId::new(self.completed.load(Ordering::Acquire)))
    }
}

/// Completed submissions are recorded by explicit waits and by one lazy
/// waiter for sampling notifications. With no notifications it sleeps.
#[derive(Default)]
pub(super) struct SubmissionCompletions {
    progress: Arc<Progress>,
    waiter: Mutex<Option<Waiter>>,
}

impl SubmissionCompletions {
    pub(super) fn record(&self, completed: Option<SubmissionId>) {
        self.progress.record(completed);
    }

    pub(super) fn latest(&self) -> Result<Option<SubmissionId>, GpuError> {
        self.progress.latest()
    }

    fn track(&self, raw: Arc<dyn RhiDevice>, lost: Arc<AtomicBool>, submission: SubmissionId) {
        if self.progress.failed.load(Ordering::Acquire)
            || self.progress.completed.load(Ordering::Acquire) >= submission.get()
        {
            return;
        }
        let mut waiter = self.waiter.lock().unwrap();
        if waiter.is_none() {
            match Waiter::spawn(raw, Arc::clone(&self.progress), lost) {
                Ok(started) => *waiter = Some(started),
                Err(error) => {
                    self.progress
                        .fail(format!("could not start GPU completion waiter: {error}"));
                    return;
                }
            }
        }
        let waiter = waiter.as_mut().unwrap();
        if submission.get() <= waiter.requested {
            return;
        }
        waiter.requested = submission.get();
        if waiter.jobs.as_ref().unwrap().send(submission).is_err() {
            self.progress.fail("GPU completion waiter stopped".into());
        }
    }
}

struct Waiter {
    jobs: Option<mpsc::Sender<SubmissionId>>,
    thread: Option<JoinHandle<()>>,
    requested: u64,
}

impl Waiter {
    fn spawn(
        raw: Arc<dyn RhiDevice>,
        progress: Arc<Progress>,
        lost: Arc<AtomicBool>,
    ) -> std::io::Result<Self> {
        let (jobs, inbox) = mpsc::channel::<SubmissionId>();
        let thread = thread::Builder::new()
            .name("gpu-submission-completions".into())
            .spawn(move || {
                while let Ok(mut target) = inbox.recv() {
                    for later in inbox.try_iter() {
                        target = target.max(later);
                    }
                    match raw.poll(PollMode::WaitFor(target)) {
                        Ok(completed) => progress.record(completed.latest_completed),
                        Err(error) => {
                            if matches!(error, RhiError::DeviceLost { .. }) {
                                lost.store(true, Ordering::Release);
                            }
                            progress.fail(format!("GPU submission completion failed: {error}"));
                            break;
                        }
                    }
                }
            })?;
        Ok(Self {
            jobs: Some(jobs),
            thread: Some(thread),
            requested: 0,
        })
    }
}

impl Drop for Waiter {
    fn drop(&mut self) {
        drop(self.jobs.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl GpuDevice {
    pub(crate) fn completed_submission(&self) -> Result<Option<SubmissionId>, GpuError> {
        if self.device_lost.load(Ordering::Acquire) {
            return Err(GpuError::Command("GPU device is lost".into()));
        }
        self.completion.latest()
    }

    pub(crate) fn track_completion(&self, submission: SubmissionId) {
        // Sampling names an already submitted operation on this device.
        if self
            .latest_submission
            .lock()
            .unwrap()
            .is_none_or(|latest| submission > latest)
        {
            return;
        }
        self.completion.track(
            Arc::clone(&self.raw),
            Arc::clone(&self.device_lost),
            submission,
        );
    }
}
