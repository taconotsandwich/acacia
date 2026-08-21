use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus, EditorRefreshHint,
    EditorSession,
};
use acacia_editor::state::ConsoleEntry;
use acacia_import::{ImportFailure, ImportFailureContext, ImportOutcome};

use super::events::{completed_message, import_outcome_changes, ImportedAssetChanges};
use super::flight::ImportRetryBatch;
use super::ImportFlight;

enum BackgroundImportTerminal {
    Complete {
        message: String,
    },
    Fail {
        kind: EditorCommandErrorKind,
        message: String,
    },
}

pub(super) enum BackgroundImportResult<'a> {
    Published {
        outcomes: &'a [ImportOutcome],
        apply: EditorCommandResult,
    },
    Cancelled,
    WorkerFailed {
        kind: EditorCommandErrorKind,
        message: String,
        refresh_hints: Vec<EditorRefreshHint>,
    },
}

pub(super) enum BackgroundWorkerFailure {
    Import(ImportFailure),
    Infrastructure(String),
}

pub(super) struct BackgroundImportEffect {
    pub(super) changes: ImportedAssetChanges,
    pub(super) refresh_hints: Vec<EditorRefreshHint>,
    pub(super) retry_batch: Option<ImportRetryBatch>,
}

pub(super) fn apply_background_import_terminal(
    session: &mut EditorSession,
    flight: ImportFlight,
    result: BackgroundImportResult<'_>,
) -> BackgroundImportEffect {
    match result {
        BackgroundImportResult::Published { outcomes, apply } => {
            let apply = reduce_background_import_apply(apply, outcomes);
            match apply.terminal {
                BackgroundImportTerminal::Complete { message } => {
                    session.complete_job(flight.job_id, message);
                }
                BackgroundImportTerminal::Fail { kind, message } => {
                    session.fail_job(flight.job_id, kind, message);
                }
            }
            BackgroundImportEffect {
                changes: apply.changes,
                refresh_hints: apply.refresh_hints,
                retry_batch: None,
            }
        }
        BackgroundImportResult::Cancelled => {
            session.cancel_job(flight.job_id);
            BackgroundImportEffect {
                changes: ImportedAssetChanges::default(),
                refresh_hints: vec![EditorRefreshHint::Jobs],
                retry_batch: Some(flight.into_retry_batch()),
            }
        }
        BackgroundImportResult::WorkerFailed {
            kind,
            message,
            mut refresh_hints,
        } => {
            session.fail_job(flight.job_id, kind, message);
            refresh_hints.push(EditorRefreshHint::Jobs);
            BackgroundImportEffect {
                changes: ImportedAssetChanges::default(),
                refresh_hints,
                retry_batch: Some(flight.into_retry_batch()),
            }
        }
    }
}

pub(super) fn apply_background_import_failure(
    session: &mut EditorSession,
    flight: ImportFlight,
    failure: BackgroundWorkerFailure,
) -> BackgroundImportEffect {
    let (kind, message, refresh_hints) = match failure {
        BackgroundWorkerFailure::Import(failure) => {
            let kind = match failure.context() {
                ImportFailureContext::Project { .. } => EditorCommandErrorKind::Project,
                ImportFailureContext::Importer { .. } => EditorCommandErrorKind::ExternalTool,
                ImportFailureContext::Source { .. } | ImportFailureContext::Action { .. } => {
                    EditorCommandErrorKind::Asset
                }
            };
            let message = failure.to_string();
            let refresh_hints = if session.report_import_failure(&failure) {
                vec![EditorRefreshHint::Inspector, EditorRefreshHint::Console]
            } else {
                vec![EditorRefreshHint::Console]
            };
            (kind, message, refresh_hints)
        }
        BackgroundWorkerFailure::Infrastructure(error) => {
            let message = format!("Auto-import worker failed: {error}");
            session.push_console_entry(ConsoleEntry::warn(message.clone(), "assets"));
            (
                EditorCommandErrorKind::Unknown,
                message,
                vec![EditorRefreshHint::Console],
            )
        }
    };
    apply_background_import_terminal(
        session,
        flight,
        BackgroundImportResult::WorkerFailed {
            kind,
            message,
            refresh_hints,
        },
    )
}

struct BackgroundImportApply {
    changes: ImportedAssetChanges,
    terminal: BackgroundImportTerminal,
    refresh_hints: Vec<EditorRefreshHint>,
}

fn reduce_background_import_apply(
    result: EditorCommandResult,
    outcomes: &[ImportOutcome],
) -> BackgroundImportApply {
    let EditorCommandResult {
        status,
        message,
        error_kind,
        mut refresh_hints,
        ..
    } = result;
    if !refresh_hints.contains(&EditorRefreshHint::Jobs) {
        refresh_hints.push(EditorRefreshHint::Jobs);
    }
    match status {
        EditorCommandStatus::Failed => BackgroundImportApply {
            changes: ImportedAssetChanges::default(),
            terminal: BackgroundImportTerminal::Fail {
                kind: error_kind.expect("failed background import apply must report an error kind"),
                message,
            },
            refresh_hints,
        },
        EditorCommandStatus::Succeeded | EditorCommandStatus::NoOp => BackgroundImportApply {
            changes: import_outcome_changes(outcomes),
            terminal: BackgroundImportTerminal::Complete {
                message: completed_message(outcomes),
            },
            refresh_hints,
        },
    }
}

#[cfg(test)]
#[path = "../../../tests/app/background_work/import_watcher/terminal/mod.rs"]
mod tests;
