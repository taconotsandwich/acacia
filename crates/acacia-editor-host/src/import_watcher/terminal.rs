use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus, EditorRefreshHint,
    EditorSession,
};
use acacia_editor::state::ConsoleEntry;
use acacia_import::{ImportFailure, ImportFailureContext, ImportOutcome};

use super::ImportFlight;
use super::events::completed_message;
use super::flight::ImportRetryBatch;
use super::{ImportedAssetChanges, import_outcome_changes};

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
            let requested = flight.requested.as_deref();
            let apply = reduce_background_import_apply(apply, outcomes, requested.is_some());
            match apply.terminal {
                BackgroundImportTerminal::Complete { message } => {
                    // Outcomes name their sources relative to assets/.
                    let asset = requested.and_then(|source| {
                        let source = source.strip_prefix("assets/").unwrap_or(source);
                        outcomes
                            .iter()
                            .find(|outcome| outcome.source_path == source)
                    });
                    match asset {
                        Some(outcome) => session.complete_job_with_result(
                            flight.job_id,
                            message,
                            serde_json::json!({ "assetId": outcome.asset_id.to_string() }),
                        ),
                        None => session.complete_job(flight.job_id, message),
                    };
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
    requested: bool,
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
                message: completed_message(outcomes, requested),
            },
            refresh_hints,
        },
    }
}

#[cfg(test)]
#[path = "../tests/import_watcher/terminal/mod.rs"]
mod tests;
