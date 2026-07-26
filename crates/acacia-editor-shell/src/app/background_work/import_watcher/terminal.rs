use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus, EditorRefreshHint,
    EditorSession,
};
use acacia_import::ImportOutcome;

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
    },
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
        BackgroundImportResult::WorkerFailed { kind, message } => {
            session.fail_job(flight.job_id, kind, message);
            BackgroundImportEffect {
                changes: ImportedAssetChanges::default(),
                refresh_hints: vec![EditorRefreshHint::Jobs],
                retry_batch: Some(flight.into_retry_batch()),
            }
        }
    }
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
mod tests {
    use super::*;
    use std::path::PathBuf;

    use acacia_core::AssetId;
    use acacia_editor::session::{EditorJobKind, EditorJobStatus};
    use acacia_import::{ArtifactChange, ArtifactChangeKind, ImportBatchCancellation};

    fn changed_outcome() -> ImportOutcome {
        let asset_id = AssetId::new();
        ImportOutcome {
            asset_id,
            importer_id: "test".to_string(),
            source_path: "assets/changed.test".to_string(),
            executed: true,
            artifacts: vec![ArtifactChange {
                kind: ArtifactChangeKind::Added,
                asset_id,
                subasset: None,
                type_name: "TestAsset".to_string(),
                output_path: PathBuf::from("/opaque/test-output"),
                object_sha256: acacia_asset::hash_bytes(b"changed"),
                dependencies: Vec::new(),
            }],
        }
    }

    #[test]
    fn apply_failure_emits_no_renderer_changes_or_success_terminal() {
        let outcomes = vec![changed_outcome()];
        let result = EditorCommandResult::failed(
            "published generation could not be loaded",
            "assets",
            EditorCommandErrorKind::Asset,
            vec![EditorRefreshHint::Console],
        );

        let apply = reduce_background_import_apply(result, &outcomes);

        assert!(apply.changes.is_empty());
        assert_eq!(
            apply.refresh_hints,
            vec![EditorRefreshHint::Console, EditorRefreshHint::Jobs]
        );
        let BackgroundImportTerminal::Fail { kind, message } = apply.terminal else {
            panic!("failed apply must fail the job");
        };
        assert_eq!(kind, EditorCommandErrorKind::Asset);
        assert_eq!(message, "published generation could not be loaded");
    }

    #[test]
    fn published_terminal_remains_authoritative_after_a_cancel_request() {
        let mut session = EditorSession::new();
        let job_id = session.enqueue_job(EditorJobKind::ImportAssets, "Auto-import changed asset");
        session.start_job(job_id);
        let flight = ImportFlight::new(
            job_id,
            ImportBatchCancellation::new(),
            vec!["assets/changed.test".to_string()],
        );
        assert!(flight.request_cancel(job_id));
        let outcomes = vec![changed_outcome()];

        let effect = apply_background_import_terminal(
            &mut session,
            flight,
            BackgroundImportResult::Published {
                outcomes: &outcomes,
                apply: EditorCommandResult::succeeded(
                    "Applied background auto-import.",
                    "assets",
                    vec![EditorRefreshHint::Assets],
                ),
            },
        );

        assert!(!effect.changes.is_empty());
        assert!(effect.retry_batch.is_none());
        assert_eq!(
            session
                .jobs()
                .iter()
                .find(|job| job.id == job_id)
                .expect("auto-import job")
                .status,
            EditorJobStatus::Succeeded
        );
    }
}
