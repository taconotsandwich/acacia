//! What a server that keeps the jobs of its clients asks of a run.

use std::{path::Path, sync::Arc};

use acacia_editor_protocol::{jobs::board::JobBoard, routes::Route};

use super::HostedRun;
use crate::routes::job_record::{JobRecord, is_project};

impl HostedRun {
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Whether the run asks for what a job left. That is over as soon as it is
    /// asked and no job of its own.
    pub fn is_question(&self) -> bool {
        matches!(&self.steps[..], [step] if !self.is_batch && matches!(step.spec.route, Route::Builtin(_)))
    }

    /// The record of this run as job number `sequence` on `board`, with at most
    /// `max_bytes` of text as its result. It is shown there as running from here on.
    pub fn record_on(
        &self,
        board: Arc<JobBoard>,
        sequence: u64,
        project: Option<&Path>,
        max_bytes: usize,
    ) -> JobRecord {
        let project = project
            .filter(|project| self.leaves_record() && is_project(project))
            .map(Path::to_owned);
        JobRecord::on_board(board, sequence, &self.label, project, max_bytes)
    }
}
