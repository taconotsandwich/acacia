use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::session::{EditorJobId, EditorJobStatus, EditorSession};
use acacia_import::{ImportBatchActionCompletion, ImportBatchProgress};

use super::events::asset_file_name;

pub(super) struct PendingJobProgress {
    pub(super) job_id: EditorJobId,
    pub(super) progress_percent: u8,
    message: String,
}

pub(super) fn import_progress_update(
    job_id: EditorJobId,
    progress: ImportBatchProgress,
    current_percent: u8,
) -> PendingJobProgress {
    let (progress_percent, message) = match progress {
        ImportBatchProgress::Planning => (0, "Planning import batch.".to_string()),
        ImportBatchProgress::PlanExpanded { source_paths } => (
            0,
            format!("Expanded import batch to {} source(s).", source_paths.len()),
        ),
        ImportBatchProgress::Planned { actions } => {
            (0, format!("Planned {} import action(s).", actions.len()))
        }
        ImportBatchProgress::ActionStarted { action } => (
            current_percent,
            format!("Importing {}.", asset_file_name(&action.source_path)),
        ),
        ImportBatchProgress::ActionAdvanced { action, update } => {
            let source = asset_file_name(&action.source_path);
            let message = match update.total {
                Some(total) => format!(
                    "Importing {source}: {} ({}/{}).",
                    update.stage, update.completed, total
                ),
                None => format!(
                    "Importing {source}: {} ({} complete).",
                    update.stage, update.completed
                ),
            };
            (current_percent, message)
        }
        ImportBatchProgress::ActionCompleted {
            action,
            completed,
            total,
            completion,
        } => {
            let message = match completion {
                ImportBatchActionCompletion::Executed => format!(
                    "Imported {} ({completed}/{total}).",
                    asset_file_name(&action.source_path)
                ),
                ImportBatchActionCompletion::Skipped => format!(
                    "Skipped current asset {} ({completed}/{total}).",
                    asset_file_name(&action.source_path)
                ),
            };
            (prepublication_percent(completed, total), message)
        }
        ImportBatchProgress::Publishing { completed, total } => (
            prepublication_percent(completed, total),
            format!("Publishing import batch ({completed}/{total})."),
        ),
        ImportBatchProgress::Published {
            completed, total, ..
        } => (
            100,
            format!("Published import batch ({completed}/{total})."),
        ),
    };
    PendingJobProgress {
        job_id,
        progress_percent,
        message,
    }
}

fn prepublication_percent(completed: usize, total: usize) -> u8 {
    if total == 0 {
        return 0;
    }
    completed
        .saturating_mul(100)
        .checked_div(total)
        .unwrap_or(0)
        .min(99) as u8
}

pub(super) fn job_progress_percent(
    session: &Rc<RefCell<EditorSession>>,
    job_id: EditorJobId,
) -> u8 {
    session
        .borrow()
        .jobs()
        .iter()
        .find(|job| job.id == job_id)
        .map_or(0, |job| job.progress_percent)
}

pub(super) fn job_status(
    session: &Rc<RefCell<EditorSession>>,
    job_id: EditorJobId,
) -> Option<EditorJobStatus> {
    session
        .borrow()
        .jobs()
        .iter()
        .find(|job| job.id == job_id)
        .map(|job| job.status.clone())
}

pub(super) fn flush_pending_progress(
    session: &Rc<RefCell<EditorSession>>,
    pending: &mut Option<PendingJobProgress>,
) -> bool {
    let Some(pending) = pending.take() else {
        return false;
    };
    if job_status(session, pending.job_id) != Some(EditorJobStatus::Running) {
        return false;
    }
    session.borrow_mut().update_job_progress(
        pending.job_id,
        pending.progress_percent,
        pending.message,
    );
    true
}

#[cfg(test)]
#[path = "../../../tests/app/background_work/import_watcher/progress/mod.rs"]
mod tests;
