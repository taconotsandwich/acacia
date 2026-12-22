use std::collections::HashMap;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use super::{
    EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus, EditorRefreshHint, EditorSession,
    merge_refresh_hints,
};

fn unix_time_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Names one job for as long as the session lives: a project opened later does
/// not use the ids of an earlier one again.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Hash)]
pub struct EditorJobId(pub(super) u64);

impl EditorJobId {
    pub fn value(self) -> u64 {
        self.0
    }

    pub fn from_u64(value: u64) -> Self {
        Self(value)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EditorJobKind {
    OpenProject,
    SaveWorld,
    ImportAssets,
    BuildScripts,
    /// Compiling the project's native Rust plugin crates - the other half of a
    /// project's compiled code, and a first-class kind for the same reason
    /// `BuildScripts` is: play mode refuses to enter without it.
    BuildNativePlugins,
    Custom(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EditorJobStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EditorJobSnapshot {
    pub id: EditorJobId,
    pub kind: EditorJobKind,
    pub label: String,
    pub status: EditorJobStatus,
    pub progress_percent: u8,
    pub message: String,
    pub error_kind: Option<EditorCommandErrorKind>,
    /// What a finished job produced, for whoever follows it.
    pub result: Option<serde_json::Value>,
    pub queued_at_ms: u64,
    pub started_at_ms: Option<u64>,
    pub duration_ms: Option<f64>,
}

/// One long call as the Tasks panel shows it: a run job of the session's host,
/// under the id every other reader of that job knows it by.
#[derive(Clone, Debug, PartialEq)]
pub struct RunJobSnapshot {
    pub id: String,
    pub label: String,
    pub status: EditorJobStatus,
    pub progress_percent: u8,
    pub message: String,
    pub queued_at_ms: u64,
    pub started_at_ms: Option<u64>,
    pub duration_ms: Option<f64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EditorJobOperation {
    NoOp,
    /// Owned by a background coordinator; Run cannot complete it synchronously.
    Background,
    SaveWorld,
    BuildScripts,
    ReimportStaleAssets,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EditorJobRequest {
    pub kind: EditorJobKind,
    pub label: String,
    pub operation: EditorJobOperation,
}

impl EditorJobRequest {
    pub fn new(kind: EditorJobKind, label: impl Into<String>) -> Self {
        Self {
            kind,
            label: label.into(),
            operation: EditorJobOperation::NoOp,
        }
    }

    pub fn with_operation(mut self, operation: EditorJobOperation) -> Self {
        self.operation = operation;
        self
    }
}

#[derive(Debug)]
pub(super) struct JobDomain {
    snapshots: Vec<EditorJobSnapshot>,
    operations: Vec<(EditorJobId, EditorJobOperation)>,
    started_at: HashMap<EditorJobId, Instant>,
    next_id: u64,
    run_jobs: Vec<RunJobSnapshot>,
}

impl Default for JobDomain {
    fn default() -> Self {
        Self {
            snapshots: Vec::new(),
            operations: Vec::new(),
            started_at: HashMap::new(),
            next_id: 1,
            run_jobs: Vec::new(),
        }
    }
}

impl JobDomain {
    pub(super) fn reset_project(&mut self) {
        *self = Self {
            next_id: self.next_id,
            ..Self::default()
        };
    }

    fn snapshots(&self) -> Vec<EditorJobSnapshot> {
        self.snapshots.clone()
    }

    fn job(&self, id: EditorJobId) -> Option<EditorJobSnapshot> {
        self.snapshots.iter().find(|job| job.id == id).cloned()
    }

    fn queued_after(&self, seen: Option<EditorJobId>) -> Vec<EditorJobSnapshot> {
        let queued = self.snapshots.iter().filter(|job| Some(job.id) > seen);
        queued.cloned().collect()
    }

    fn enqueue(&mut self, request: EditorJobRequest) -> EditorJobId {
        let id = EditorJobId(self.next_id);
        self.next_id += 1;
        let label = request.label;
        self.snapshots.push(EditorJobSnapshot {
            id,
            kind: request.kind,
            label: label.clone(),
            status: EditorJobStatus::Queued,
            progress_percent: 0,
            message: format!("Queued {label}."),
            error_kind: None,
            result: None,
            queued_at_ms: unix_time_ms(),
            started_at_ms: None,
            duration_ms: None,
        });
        self.operations.push((id, request.operation));
        id
    }

    fn next_queued_id(&self) -> Option<EditorJobId> {
        self.snapshots
            .iter()
            .find(|job| job.status == EditorJobStatus::Queued)
            .map(|job| job.id)
    }

    fn status(&self, id: EditorJobId) -> Option<EditorJobStatus> {
        self.snapshots
            .iter()
            .find(|job| job.id == id)
            .map(|job| job.status.clone())
    }

    fn operation(&self, id: EditorJobId) -> EditorJobOperation {
        self.operations
            .iter()
            .find(|(job_id, _)| *job_id == id)
            .map(|(_, operation)| operation.clone())
            .unwrap_or(EditorJobOperation::NoOp)
    }

    fn is_cancelled(&self, id: EditorJobId) -> bool {
        self.snapshots
            .iter()
            .any(|job| job.id == id && job.status == EditorJobStatus::Cancelled)
    }

    fn start(&mut self, id: EditorJobId) -> EditorCommandResult {
        let Some(job) = self.job_mut(id) else {
            return Self::missing_job(id);
        };
        if job.status != EditorJobStatus::Queued {
            return EditorCommandResult::no_op(
                format!("Job {} is not queued.", id.value()),
                "jobs",
                vec![EditorRefreshHint::Jobs],
            );
        }

        let started_at_ms = unix_time_ms();
        job.status = EditorJobStatus::Running;
        job.message = format!("Running {}.", job.label);
        job.started_at_ms = Some(started_at_ms);
        self.started_at.insert(id, Instant::now());
        EditorCommandResult::succeeded(
            format!("Started job {}.", id.value()),
            "jobs",
            vec![EditorRefreshHint::Jobs],
        )
    }

    fn update_progress(
        &mut self,
        id: EditorJobId,
        progress_percent: u8,
        message: impl Into<String>,
    ) -> EditorCommandResult {
        let Some(job) = self.job_mut(id) else {
            return Self::missing_job(id);
        };
        if job.status != EditorJobStatus::Running {
            return EditorCommandResult::no_op(
                format!("Job {} is not running.", id.value()),
                "jobs",
                vec![EditorRefreshHint::Jobs],
            );
        }

        job.progress_percent = progress_percent.min(100);
        job.message = message.into();
        EditorCommandResult::succeeded(
            format!("Updated job {}.", id.value()),
            "jobs",
            vec![EditorRefreshHint::Jobs],
        )
    }

    fn complete(&mut self, id: EditorJobId, message: impl Into<String>) -> EditorCommandResult {
        let duration_ms = self
            .started_at
            .get(&id)
            .map_or(0.0, |started| started.elapsed().as_secs_f64() * 1000.0);
        let Some(job) = self.job_mut(id) else {
            return Self::missing_job(id);
        };
        if !matches!(job.status, EditorJobStatus::Queued | EditorJobStatus::Running) {
            return Self::already_terminal(id);
        }

        job.status = EditorJobStatus::Succeeded;
        job.progress_percent = 100;
        job.message = message.into();
        job.error_kind = None;
        job.duration_ms = Some(duration_ms);
        self.started_at.remove(&id);
        EditorCommandResult::succeeded(
            format!("Completed job {}.", id.value()),
            "jobs",
            vec![EditorRefreshHint::Jobs],
        )
    }

    fn fail(
        &mut self,
        id: EditorJobId,
        error_kind: EditorCommandErrorKind,
        message: impl Into<String>,
    ) -> EditorCommandResult {
        let duration_ms = self
            .started_at
            .get(&id)
            .map_or(0.0, |started| started.elapsed().as_secs_f64() * 1000.0);
        let Some(job) = self.job_mut(id) else {
            return Self::missing_job(id);
        };
        if !matches!(job.status, EditorJobStatus::Queued | EditorJobStatus::Running) {
            return Self::already_terminal(id);
        }

        let message = message.into();
        job.status = EditorJobStatus::Failed;
        job.message = message.clone();
        job.error_kind = Some(error_kind.clone());
        job.duration_ms = Some(duration_ms);
        self.started_at.remove(&id);
        EditorCommandResult::failed(
            message,
            "jobs",
            error_kind,
            vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console],
        )
    }

    fn cancel(&mut self, id: EditorJobId) -> EditorCommandResult {
        let duration_ms = self
            .started_at
            .get(&id)
            .map_or(0.0, |started| started.elapsed().as_secs_f64() * 1000.0);
        let Some(job) = self.job_mut(id) else {
            return Self::missing_job(id);
        };
        if !matches!(job.status, EditorJobStatus::Queued | EditorJobStatus::Running) {
            return Self::already_terminal(id);
        }

        job.status = EditorJobStatus::Cancelled;
        job.message = format!("Cancelled {}.", job.label);
        job.duration_ms = Some(duration_ms);
        self.started_at.remove(&id);
        EditorCommandResult::succeeded(
            format!("Cancelled job {}.", id.value()),
            "jobs",
            vec![EditorRefreshHint::Jobs],
        )
    }

    fn forget_finished(&mut self, id: EditorJobId) {
        if self.snapshots.iter().any(|job| {
            job.id == id
                && matches!(
                    job.status,
                    EditorJobStatus::Succeeded | EditorJobStatus::Failed | EditorJobStatus::Cancelled
                )
        }) {
            self.snapshots.retain(|job| job.id != id);
            self.operations.retain(|(job_id, _)| *job_id != id);
            self.started_at.remove(&id);
        }
    }

    fn run_jobs(&self) -> &[RunJobSnapshot] {
        &self.run_jobs
    }

    fn add_run_job(&mut self, job: RunJobSnapshot) {
        self.run_jobs.push(job);
    }

    fn remove_run_job(&mut self, id: &str) {
        self.run_jobs.retain(|job| job.id != id);
    }

    fn update_run_job(&mut self, job: RunJobSnapshot) -> bool {
        match self.run_jobs.iter_mut().find(|shown| shown.id == job.id) {
            Some(shown) if *shown != job => {
                *shown = job;
                true
            }
            _ => false,
        }
    }

    fn clear_finished_run_jobs(&mut self) -> EditorCommandResult {
        self.run_jobs
            .retain(|job| matches!(job.status, EditorJobStatus::Queued | EditorJobStatus::Running));
        EditorCommandResult::succeeded("Cleared finished jobs.", "jobs", vec![EditorRefreshHint::Jobs])
    }

    fn job_mut(&mut self, id: EditorJobId) -> Option<&mut EditorJobSnapshot> {
        self.snapshots.iter_mut().find(|job| job.id == id)
    }

    fn missing_job(id: EditorJobId) -> EditorCommandResult {
        EditorCommandResult::failed(
            format!("Job {} was not found.", id.value()),
            "jobs",
            EditorCommandErrorKind::Validation,
            vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console],
        )
    }

    fn already_terminal(id: EditorJobId) -> EditorCommandResult {
        EditorCommandResult::no_op(
            format!("Job {} is already terminal.", id.value()),
            "jobs",
            vec![EditorRefreshHint::Jobs],
        )
    }
}

impl EditorSession {
    pub fn jobs(&self) -> Vec<EditorJobSnapshot> {
        self.jobs.snapshots()
    }

    /// One job as it stands now, while the session still holds it.
    pub fn job(&self, id: EditorJobId) -> Option<EditorJobSnapshot> {
        self.jobs.job(id)
    }

    /// The jobs queued since `seen`, oldest first, or every job the session
    /// holds when none was seen.
    pub fn jobs_after(&self, seen: Option<EditorJobId>) -> Vec<EditorJobSnapshot> {
        self.jobs.queued_after(seen)
    }

    pub fn enqueue_job(&mut self, kind: EditorJobKind, label: impl Into<String>) -> EditorJobId {
        self.enqueue_job_request(EditorJobRequest::new(kind, label))
    }

    pub fn enqueue_job_request(&mut self, request: EditorJobRequest) -> EditorJobId {
        self.jobs.enqueue(request)
    }

    pub fn run_next_job(&mut self) -> EditorCommandResult {
        let Some(id) = self.jobs.next_queued_id() else {
            return EditorCommandResult::no_op("No queued jobs.", "jobs", vec![EditorRefreshHint::Jobs]);
        };
        self.run_job(id)
    }

    pub fn run_job(&mut self, id: EditorJobId) -> EditorCommandResult {
        let Some(status) = self.jobs.status(id) else {
            return JobDomain::missing_job(id);
        };

        match status {
            EditorJobStatus::Queued => {
                let started = self.start_job(id);
                if started.status != EditorCommandStatus::Succeeded {
                    return started;
                }
            }
            EditorJobStatus::Running => {}
            EditorJobStatus::Succeeded | EditorJobStatus::Failed | EditorJobStatus::Cancelled => {
                return EditorCommandResult::no_op(
                    format!("Job {} is already terminal.", id.value()),
                    "jobs",
                    vec![EditorRefreshHint::Jobs],
                );
            }
        }

        let operation = self.jobs.operation(id);
        let result = match operation {
            EditorJobOperation::Background => {
                return EditorCommandResult::no_op(
                    "The background worker owns this job.",
                    "jobs",
                    vec![EditorRefreshHint::Jobs],
                );
            }
            EditorJobOperation::NoOp => {
                self.update_job_progress(id, 100, "Job completed.");
                EditorCommandResult::succeeded("Job completed.", "jobs", vec![EditorRefreshHint::Jobs])
            }
            EditorJobOperation::SaveWorld => self.save_world(),
            EditorJobOperation::BuildScripts => self.build_scripts(),
            EditorJobOperation::ReimportStaleAssets => self.reimport_stale_assets(),
        };

        if self.jobs.is_cancelled(id) {
            return EditorCommandResult::no_op(
                format!("Job {} was cancelled.", id.value()),
                "jobs",
                vec![EditorRefreshHint::Jobs],
            );
        }

        match result.status {
            EditorCommandStatus::Succeeded | EditorCommandStatus::NoOp => {
                let operation_refresh_hints = result.refresh_hints.clone();
                let message = if result.message.is_empty() {
                    "Job completed.".to_string()
                } else {
                    result.message.clone()
                };
                let mut completed = self.complete_job(id, message);
                merge_refresh_hints(&mut completed.refresh_hints, operation_refresh_hints);
                completed
            }
            EditorCommandStatus::Failed => {
                let operation_refresh_hints = result.refresh_hints;
                let mut failed = self.fail_job(
                    id,
                    result.error_kind.clone().unwrap_or(EditorCommandErrorKind::Unknown),
                    result.message,
                );
                merge_refresh_hints(&mut failed.refresh_hints, operation_refresh_hints);
                failed
            }
        }
    }

    pub fn start_job(&mut self, id: EditorJobId) -> EditorCommandResult {
        self.jobs.start(id)
    }

    pub fn update_job_progress(
        &mut self,
        id: EditorJobId,
        progress_percent: u8,
        message: impl Into<String>,
    ) -> EditorCommandResult {
        self.jobs.update_progress(id, progress_percent, message)
    }

    pub fn complete_job(&mut self, id: EditorJobId, message: impl Into<String>) -> EditorCommandResult {
        self.jobs.complete(id, message)
    }

    pub fn complete_job_with_result(
        &mut self,
        id: EditorJobId,
        message: impl Into<String>,
        result: serde_json::Value,
    ) -> EditorCommandResult {
        let completed = self.jobs.complete(id, message);
        if completed.status == EditorCommandStatus::Succeeded
            && let Some(job) = self.jobs.job_mut(id)
        {
            job.result = Some(result);
        }
        completed
    }

    pub fn fail_job(
        &mut self,
        id: EditorJobId,
        error_kind: EditorCommandErrorKind,
        message: impl Into<String>,
    ) -> EditorCommandResult {
        self.jobs.fail(id, error_kind, message)
    }

    pub fn cancel_job(&mut self, id: EditorJobId) -> EditorCommandResult {
        self.jobs.cancel(id)
    }

    /// Release one retained terminal job without touching other services' history.
    pub fn forget_finished_job(&mut self, id: EditorJobId) {
        self.jobs.forget_finished(id);
    }

    /// The run jobs the Tasks panel shows, oldest first. Opening a project
    /// drops them all, so a run whose job is gone from here belongs to a
    /// project that has closed.
    pub fn run_jobs(&self) -> &[RunJobSnapshot] {
        self.jobs.run_jobs()
    }

    /// Show a run job in the Tasks panel, after those it shows already.
    pub fn add_run_job(&mut self, job: RunJobSnapshot) {
        self.jobs.add_run_job(job);
    }

    /// Show how a run job stands now, and answer whether that changed. One the
    /// panel no longer shows stays out of it.
    pub fn update_run_job(&mut self, job: RunJobSnapshot) -> bool {
        self.jobs.update_run_job(job)
    }

    /// Take a run job off the Tasks panel.
    pub fn remove_run_job(&mut self, id: &str) {
        self.jobs.remove_run_job(id);
    }

    /// Take every finished run job off the Tasks panel. The host still answers
    /// for them.
    pub fn clear_finished_run_jobs(&mut self) -> EditorCommandResult {
        self.jobs.clear_finished_run_jobs()
    }
}
