use std::collections::HashSet;

use super::{
    merge_refresh_hints, EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus,
    EditorRefreshHint, EditorService,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct EditorJobId(pub(super) u64);

impl EditorJobId {
    pub fn as_u64(self) -> u64 {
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EditorJobSnapshot {
    pub id: EditorJobId,
    pub kind: EditorJobKind,
    pub label: String,
    pub status: EditorJobStatus,
    pub progress_percent: u8,
    pub message: String,
    pub error_kind: Option<EditorCommandErrorKind>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EditorJobOperation {
    NoOp,
    SaveWorld,
    BuildScripts,
    ImportAsset(String),
    ReimportAsset(String),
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

impl EditorService {
    pub fn jobs(&self) -> Vec<EditorJobSnapshot> {
        self.jobs.clone()
    }

    pub fn enqueue_job(&mut self, kind: EditorJobKind, label: impl Into<String>) -> EditorJobId {
        self.enqueue_job_request(EditorJobRequest::new(kind, label))
    }

    pub fn enqueue_job_request(&mut self, request: EditorJobRequest) -> EditorJobId {
        let id = EditorJobId(self.next_job_id);
        self.next_job_id += 1;
        let label = request.label;
        self.jobs.push(EditorJobSnapshot {
            id,
            kind: request.kind,
            label: label.clone(),
            status: EditorJobStatus::Queued,
            progress_percent: 0,
            message: format!("Queued {label}."),
            error_kind: None,
        });
        self.job_operations.push((id, request.operation));
        id
    }

    pub fn run_next_job(&mut self) -> EditorCommandResult {
        let Some(id) = self
            .jobs
            .iter()
            .find(|job| job.status == EditorJobStatus::Queued)
            .map(|job| job.id)
        else {
            return EditorCommandResult::no_op(
                "No queued jobs.",
                "jobs",
                vec![EditorRefreshHint::Jobs],
            );
        };
        self.run_job(id)
    }

    pub fn run_job(&mut self, id: EditorJobId) -> EditorCommandResult {
        let Some(status) = self
            .jobs
            .iter()
            .find(|job| job.id == id)
            .map(|job| job.status.clone())
        else {
            return EditorCommandResult::failed(
                format!("Job {} was not found.", id.as_u64()),
                "jobs",
                EditorCommandErrorKind::Validation,
                vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console],
            );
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
                    format!("Job {} is already terminal.", id.as_u64()),
                    "jobs",
                    vec![EditorRefreshHint::Jobs],
                );
            }
        }

        let operation = self.job_operation(id);
        let result = match operation {
            EditorJobOperation::NoOp => {
                self.update_job_progress(id, 100, "Job completed.");
                EditorCommandResult::succeeded(
                    "Job completed.",
                    "jobs",
                    vec![EditorRefreshHint::Jobs],
                )
            }
            EditorJobOperation::SaveWorld => self.save_world(),
            EditorJobOperation::BuildScripts => self.build_scripts(),
            EditorJobOperation::ImportAsset(path) => self.import_asset(&path),
            EditorJobOperation::ReimportAsset(asset_id) => self.reimport_asset(&asset_id),
            EditorJobOperation::ReimportStaleAssets => self.reimport_stale_assets(),
        };

        if self
            .jobs
            .iter()
            .any(|job| job.id == id && job.status == EditorJobStatus::Cancelled)
        {
            return EditorCommandResult::no_op(
                format!("Job {} was cancelled.", id.as_u64()),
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
                    result
                        .error_kind
                        .clone()
                        .unwrap_or(EditorCommandErrorKind::Unknown),
                    result.message,
                );
                merge_refresh_hints(&mut failed.refresh_hints, operation_refresh_hints);
                failed
            }
        }
    }

    pub fn start_job(&mut self, id: EditorJobId) -> EditorCommandResult {
        let Some(job) = self.job_mut(id) else {
            return EditorCommandResult::failed(
                format!("Job {} was not found.", id.as_u64()),
                "jobs",
                EditorCommandErrorKind::Validation,
                vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console],
            );
        };
        if job.status != EditorJobStatus::Queued {
            return EditorCommandResult::no_op(
                format!("Job {} is not queued.", id.as_u64()),
                "jobs",
                vec![EditorRefreshHint::Jobs],
            );
        }

        job.status = EditorJobStatus::Running;
        job.message = format!("Running {}.", job.label);
        EditorCommandResult::succeeded(
            format!("Started job {}.", id.as_u64()),
            "jobs",
            vec![EditorRefreshHint::Jobs],
        )
    }

    pub fn update_job_progress(
        &mut self,
        id: EditorJobId,
        progress_percent: u8,
        message: impl Into<String>,
    ) -> EditorCommandResult {
        let Some(job) = self.job_mut(id) else {
            return EditorCommandResult::failed(
                format!("Job {} was not found.", id.as_u64()),
                "jobs",
                EditorCommandErrorKind::Validation,
                vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console],
            );
        };
        if job.status != EditorJobStatus::Running {
            return EditorCommandResult::no_op(
                format!("Job {} is not running.", id.as_u64()),
                "jobs",
                vec![EditorRefreshHint::Jobs],
            );
        }

        job.progress_percent = progress_percent.min(100);
        job.message = message.into();
        EditorCommandResult::succeeded(
            format!("Updated job {}.", id.as_u64()),
            "jobs",
            vec![EditorRefreshHint::Jobs],
        )
    }

    pub fn complete_job(
        &mut self,
        id: EditorJobId,
        message: impl Into<String>,
    ) -> EditorCommandResult {
        let Some(job) = self.job_mut(id) else {
            return EditorCommandResult::failed(
                format!("Job {} was not found.", id.as_u64()),
                "jobs",
                EditorCommandErrorKind::Validation,
                vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console],
            );
        };
        if !matches!(
            job.status,
            EditorJobStatus::Queued | EditorJobStatus::Running
        ) {
            return EditorCommandResult::no_op(
                format!("Job {} is already terminal.", id.as_u64()),
                "jobs",
                vec![EditorRefreshHint::Jobs],
            );
        }

        job.status = EditorJobStatus::Succeeded;
        job.progress_percent = 100;
        job.message = message.into();
        job.error_kind = None;
        EditorCommandResult::succeeded(
            format!("Completed job {}.", id.as_u64()),
            "jobs",
            vec![EditorRefreshHint::Jobs],
        )
    }

    pub fn fail_job(
        &mut self,
        id: EditorJobId,
        error_kind: EditorCommandErrorKind,
        message: impl Into<String>,
    ) -> EditorCommandResult {
        let Some(job) = self.job_mut(id) else {
            return EditorCommandResult::failed(
                format!("Job {} was not found.", id.as_u64()),
                "jobs",
                EditorCommandErrorKind::Validation,
                vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console],
            );
        };
        if !matches!(
            job.status,
            EditorJobStatus::Queued | EditorJobStatus::Running
        ) {
            return EditorCommandResult::no_op(
                format!("Job {} is already terminal.", id.as_u64()),
                "jobs",
                vec![EditorRefreshHint::Jobs],
            );
        }

        let message = message.into();
        job.status = EditorJobStatus::Failed;
        job.message = message.clone();
        job.error_kind = Some(error_kind.clone());
        EditorCommandResult::failed(
            message,
            "jobs",
            error_kind,
            vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console],
        )
    }

    pub fn cancel_job(&mut self, id: EditorJobId) -> EditorCommandResult {
        let Some(job) = self.job_mut(id) else {
            return EditorCommandResult::failed(
                format!("Job {} was not found.", id.as_u64()),
                "jobs",
                EditorCommandErrorKind::Validation,
                vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console],
            );
        };
        if !matches!(
            job.status,
            EditorJobStatus::Queued | EditorJobStatus::Running
        ) {
            return EditorCommandResult::no_op(
                format!("Job {} is already terminal.", id.as_u64()),
                "jobs",
                vec![EditorRefreshHint::Jobs],
            );
        }

        job.status = EditorJobStatus::Cancelled;
        job.message = format!("Cancelled {}.", job.label);
        EditorCommandResult::succeeded(
            format!("Cancelled job {}.", id.as_u64()),
            "jobs",
            vec![EditorRefreshHint::Jobs],
        )
    }

    /// Drop every terminal job (Succeeded / Failed / Cancelled) from the queue,
    /// keeping only the still-active (Queued / Running) ones. Emits a `Jobs`
    /// refresh hint so the Tasks panel re-syncs from the trimmed snapshot, matching
    /// how the other job methods (`start_job`/`complete_job`/...) signal the shell.
    pub fn clear_finished_jobs(&mut self) -> EditorCommandResult {
        let active: HashSet<EditorJobId> = self
            .jobs
            .iter()
            .filter(|job| {
                matches!(
                    job.status,
                    EditorJobStatus::Queued | EditorJobStatus::Running
                )
            })
            .map(|job| job.id)
            .collect();
        self.jobs.retain(|job| active.contains(&job.id));
        self.job_operations.retain(|(id, _)| active.contains(id));
        EditorCommandResult::succeeded(
            "Cleared finished jobs.",
            "jobs",
            vec![EditorRefreshHint::Jobs],
        )
    }

    fn job_mut(&mut self, id: EditorJobId) -> Option<&mut EditorJobSnapshot> {
        self.jobs.iter_mut().find(|job| job.id == id)
    }

    fn job_operation(&self, id: EditorJobId) -> EditorJobOperation {
        self.job_operations
            .iter()
            .find(|(job_id, _)| *job_id == id)
            .map(|(_, operation)| operation.clone())
            .unwrap_or(EditorJobOperation::NoOp)
    }
}
