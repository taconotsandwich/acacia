//! The record of a run this process does, in the project the run acts on.

use std::{
    path::{Path, PathBuf},
    time::Instant,
};

use acacia_editor_protocol::{
    agentic::DEFAULT_RUN_MAX_BYTES,
    jobs::{
        Job, JobId, JobStatus, JobStore, duration_ms, new_session_id,
        output::{self, StepResults},
    },
    startup::unix_now_ms,
};
use serde_json::Value;

use crate::error::CliError;

/// The job of one run. Losing its record costs a later reader the answer, and no
/// more, so the work carries on whatever the disk says.
pub(super) struct JobRecord {
    store: JobStore,
    job: Job,
    results: StepResults,
    started: Instant,
    /// The project of a job an editor holds, which may end it before its worker does.
    editor_project: Option<PathBuf>,
}

impl JobRecord {
    /// A folder without a manifest is no project, and is left as it is.
    pub(super) fn start(project: &Path, label: &str) -> Option<Self> {
        if !project.join("acacia.toml").is_file() {
            return None;
        }
        let session = new_session_id();
        let store = JobStore::open(project, &session)
            .inspect_err(|error| {
                tracing::warn!(%error, project = %project.display(), "Cannot keep job records in the project");
            })
            .ok()?;
        let now = unix_now_ms();
        let record = Self {
            store,
            job: Job {
                job_id: JobId::new(&session, 1),
                label: label.to_owned(),
                status: JobStatus::Running,
                progress_percent: 0,
                message: format!("Running {label}."),
                cancellation_requested: false,
                result: None,
                queued_at_ms: now,
                started_at_ms: Some(now),
                duration_ms: None,
            },
            results: StepResults::new(DEFAULT_RUN_MAX_BYTES),
            started: Instant::now(),
            editor_project: None,
        };
        record.write();
        Some(record)
    }

    /// The record of `job`, which the editor that holds `project` made for the
    /// work of this process.
    pub(super) fn of_worker(project: &Path, job: &JobId) -> Result<Self, CliError> {
        let recorded = JobStore::read(project, job.as_str())
            .filter(|recorded| !recorded.status.is_terminal())
            .ok_or_else(|| CliError::WorkerJobMissing { job: job.clone() })?;
        Ok(Self {
            store: JobStore::of_worker(project),
            job: recorded,
            results: StepResults::new(DEFAULT_RUN_MAX_BYTES),
            started: Instant::now(),
            editor_project: Some(project.to_owned()),
        })
    }

    /// Keep the `result` of the step that just ended.
    pub(super) fn step_ended(&mut self, result: Value) {
        let Self {
            store, job, results, ..
        } = self;
        results.push(result, usize::MAX, &mut |text| keep_whole(store, &job.job_id, text));
    }

    /// Tell that `next` runs now that `done` of `steps` are over. The editor
    /// tells how far a job of its own is.
    pub(super) fn step_starts(&mut self, next: &str, done: usize, steps: usize) {
        if self.editor_project.is_none() {
            self.job.progress_percent = (100 * done / steps) as u8;
            self.job.message = format!("Running {next}.");
            self.write();
        }
    }

    /// End the job with what its steps came to, those of a `batch` or its only one.
    pub(super) fn finish(mut self, status: JobStatus, is_cancelled: bool, message: &str, is_batch: bool) -> JobId {
        if let Some(project) = &self.editor_project {
            match JobStore::read(project, self.job.job_id.as_str()) {
                Some(recorded) if !recorded.status.is_terminal() => self.job = recorded,
                // The editor gave up on the job, and how it left it stands.
                _ => return self.job.job_id,
            }
        }
        let duration = duration_ms(self.started.elapsed());
        let Self {
            store, job, results, ..
        } = &mut self;
        let has_failed = status != JobStatus::Succeeded;
        job.result = Some(results.take(is_batch, has_failed, &mut |text| keep_whole(store, &job.job_id, text)));
        if !has_failed {
            job.progress_percent = 100;
        }
        job.status = status;
        job.message = output::job_message(message);
        job.cancellation_requested |= is_cancelled;
        job.duration_ms = Some(duration);
        self.write();
        self.job.job_id
    }

    fn write(&self) {
        if let Err(error) = self.store.write(&self.job) {
            tracing::warn!(%error, job = %self.job.job_id, "Cannot record a job");
        }
    }
}

fn keep_whole(store: &JobStore, job: &JobId, text: &str) -> Option<String> {
    store
        .add_artifact(job.as_str(), text)
        .inspect_err(|error| tracing::warn!(%error, %job, "Cannot keep the whole of a job's result"))
        .ok()
}
