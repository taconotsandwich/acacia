//! The job of a run this process does, told to whoever asks about it.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

use acacia_editor_protocol::{
    agentic::DEFAULT_RUN_MAX_BYTES,
    jobs::{
        Job, JobId, JobStatus, JobStore,
        board::JobBoard,
        duration_ms,
        output::{self, StepResults},
    },
    startup::unix_now_ms,
};
use serde_json::Value;

use crate::error::CliError;

/// The job of one run. Losing its record costs a later reader the answer, and no
/// more, so the work carries on whatever the disk says.
pub(crate) struct JobRecord {
    id: JobId,
    keeper: Keeper,
    results: StepResults,
    started: Instant,
    is_over: bool,
}

/// Who holds a job and tells of it.
enum Keeper {
    /// This process, with the record in `project` when the job is about one.
    Board {
        board: Arc<JobBoard>,
        project: Option<PathBuf>,
    },
    /// The editor that holds `project`. It tells how far the job is, and may end
    /// it before its worker does.
    Editor { store: JobStore, project: PathBuf },
}

impl JobRecord {
    /// The one job of a foreground run on `project`. A folder without a manifest
    /// is no project, and is left as it is.
    pub(super) fn start(project: &Path, label: &str) -> Option<Self> {
        if !is_project(project) {
            return None;
        }
        let board = JobBoard::default();
        board
            .open_records(project)
            .inspect_err(|error| {
                tracing::warn!(%error, project = %project.display(), "Cannot keep job records in the project");
            })
            .ok()?;
        let project = Some(project.to_owned());
        Some(Self::on_board(
            Arc::new(board),
            1,
            label,
            project,
            DEFAULT_RUN_MAX_BYTES,
        ))
    }

    /// Job number `sequence` of the session of `board`, running from here on.
    pub(super) fn on_board(
        board: Arc<JobBoard>,
        sequence: u64,
        label: &str,
        project: Option<PathBuf>,
        max_bytes: usize,
    ) -> Self {
        let id = JobId::new(board.events().id(), sequence);
        let now = unix_now_ms();
        let job = Job {
            job_id: id.clone(),
            label: label.to_owned(),
            status: JobStatus::Running,
            progress_percent: 0,
            message: format!("Running {label}."),
            cancellation_requested: false,
            result: None,
            queued_at_ms: now,
            started_at_ms: Some(now),
            duration_ms: None,
        };
        board.post(job, project.as_deref());
        Self::held_by(Keeper::Board { board, project }, id, max_bytes)
    }

    /// The record of `job`, which the editor that holds `project` made for the
    /// work of this process.
    pub(super) fn of_worker(project: &Path, job: &JobId) -> Result<Self, CliError> {
        let keeper = Keeper::Editor {
            store: JobStore::of_worker(project),
            project: project.to_owned(),
        };
        if keeper.unfinished(job).is_none() {
            return Err(CliError::WorkerJobMissing { job: job.clone() });
        }
        Ok(Self::held_by(keeper, job.clone(), DEFAULT_RUN_MAX_BYTES))
    }

    fn held_by(keeper: Keeper, id: JobId, max_bytes: usize) -> Self {
        Self {
            id,
            keeper,
            results: StepResults::new(max_bytes),
            started: Instant::now(),
            is_over: false,
        }
    }

    #[cfg(feature = "acacia-agent")]
    pub(crate) fn id(&self) -> &JobId {
        &self.id
    }

    /// Keep the `result` of the step that just ended.
    pub(super) fn step_ended(&mut self, result: Value) {
        let is_success = result.get("error").is_none();
        let Self {
            id, keeper, results, ..
        } = self;
        let step = results.count() + 1;
        results.push(result, usize::MAX, &mut |text| keeper.keep_whole(id, step, text));
        if let Keeper::Board { board, .. } = keeper {
            board.step_ended(id.as_str(), step, is_success);
        }
    }

    /// Tell that `next` runs now that `done` of `steps` are over. The editor
    /// tells how far a job of its own is.
    pub(super) fn step_starts(&self, next: &str, done: usize, steps: usize) {
        let Keeper::Board { board, project } = &self.keeper else {
            return;
        };
        let Some(mut job) = self.keeper.unfinished(&self.id) else {
            return;
        };
        let percent = (100 * done / steps) as u8;
        let message = format!("Running {next}.");
        job.progress_percent = percent;
        job.message.clone_from(&message);
        board.post(job, project.as_deref());
        board.progressed(self.id.as_str(), percent, &message);
        // The start of a step is worth telling a reader in another process.
        board.record(self.id.as_str(), project.as_deref());
    }

    /// End the job with what its steps came to, those of a `batch` or its only one.
    pub(super) fn finish(mut self, status: JobStatus, is_cancelled: bool, message: &str, is_batch: bool) -> JobId {
        let Self {
            id, keeper, results, ..
        } = &mut self;
        let step = results.count() + 1;
        let stopped = status != JobStatus::Succeeded;
        let result = results.take(is_batch, stopped, &mut |text| keeper.keep_whole(id, step, text));
        self.end(status, is_cancelled, message, Some(result));
        self.id.clone()
    }

    fn end(&mut self, status: JobStatus, is_cancelled: bool, message: &str, result: Option<Value>) {
        self.is_over = true;
        // The editor may have given up on its job, and how it left that stands.
        let Some(mut job) = self.keeper.unfinished(&self.id) else {
            return;
        };
        if status == JobStatus::Succeeded {
            job.progress_percent = 100;
        }
        job.status = status;
        job.message = output::job_message(message);
        job.cancellation_requested |= is_cancelled;
        job.duration_ms = Some(duration_ms(self.started.elapsed()));
        job.result = result;
        match &self.keeper {
            Keeper::Board { board, project } => {
                board.post(job, project.as_deref());
                board.ended(self.id.as_str(), status);
            }
            Keeper::Editor { store, .. } => {
                if let Err(error) = store.write(&job) {
                    tracing::warn!(%error, job = %self.id, "Cannot record a job");
                }
            }
        }
    }
}

/// Work that panics, or that no thread was there for, ends its job as well.
impl Drop for JobRecord {
    fn drop(&mut self) {
        if !self.is_over && matches!(self.keeper, Keeper::Board { .. }) {
            self.end(JobStatus::Failed, false, "The work stopped without a result.", None);
        }
    }
}

/// Whether `folder` holds a project, and so a place for the records of its jobs.
pub(super) fn is_project(folder: &Path) -> bool {
    acacia_project::manifest::find_project_manifest(folder).is_ok()
}

impl Keeper {
    /// The job `id` as it stands, unless it is over.
    fn unfinished(&self, id: &JobId) -> Option<Job> {
        match self {
            Self::Board { board, .. } => board.job(id.as_str()),
            Self::Editor { project, .. } => JobStore::read(project, id.as_str()),
        }
        .filter(|job| !job.status.is_terminal())
    }

    /// Keep the whole of a result of `job` that was cut, `step` being the one it
    /// is of or, for the results of them all, the one after the last.
    fn keep_whole(&self, job: &JobId, step: usize, text: &str) -> Option<String> {
        match self {
            Self::Board { board, project } => board.spill(job.as_str(), step as u64, text, project.as_deref()),
            Self::Editor { store, .. } => store
                .add_artifact(job.as_str(), text)
                .inspect_err(|error| tracing::warn!(%error, %job, "Cannot keep the whole of a job's result"))
                .ok(),
        }
    }
}
