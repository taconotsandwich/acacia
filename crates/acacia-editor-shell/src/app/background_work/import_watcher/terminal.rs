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
mod tests {
    use super::*;
    use std::path::PathBuf;

    use acacia_asset::ImportTarget;
    use acacia_core::AssetId;
    use acacia_editor::session::{EditorJobKind, EditorJobStatus};
    use acacia_editor::state::{
        console_entries_with_diagnostics, AssetEntry, EditorDiagnosticScope, EditorState,
    };
    use acacia_import::{
        ArtifactChange, ArtifactChangeKind, ImportBatchCancellation, ImportFailureContext,
        ImportFailureKind, ImportFailurePhase,
    };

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

    fn source_failure(asset_id: AssetId) -> ImportFailure {
        ImportFailure::new(
            ImportFailurePhase::Analysis,
            ImportFailureKind::ImporterRejected,
            ImportTarget::default(),
            ImportFailureContext::Source {
                source_path: "assets/changed.test".to_string(),
                source_key: None,
                asset_id: Some(asset_id),
                importer_id: Some("test.importer".to_string()),
            },
            "fixture importer rejected the source",
        )
        .expect("valid source failure")
    }

    fn project_failure() -> ImportFailure {
        ImportFailure::new(
            ImportFailurePhase::Preparation,
            ImportFailureKind::InvalidInput,
            ImportTarget::default(),
            ImportFailureContext::Project {
                project_root: "/fixture/project".to_string(),
            },
            "fixture project import failed",
        )
        .expect("valid project failure")
    }

    fn session_with_asset(asset_id: AssetId) -> EditorSession {
        let mut state = EditorState::default();
        state.set_assets(vec![AssetEntry::new(
            asset_id.to_string(),
            "changed.test",
            "TestAsset",
            "assets/changed.test",
        )]);
        EditorSession::from_state(state)
    }

    fn active_flight(
        session: &mut EditorSession,
    ) -> (acacia_editor::session::EditorJobId, ImportFlight) {
        let job_id = session.enqueue_job(EditorJobKind::ImportAssets, "Auto-import changed asset");
        session.start_job(job_id);
        (
            job_id,
            ImportFlight::new(
                job_id,
                ImportBatchCancellation::new(),
                vec!["assets/changed.test".to_string()],
            ),
        )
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

    #[test]
    fn mapped_structured_failure_has_one_diagnostic_and_no_console_duplicate() {
        let asset_id = AssetId::new();
        let mut session = session_with_asset(asset_id);
        let (job_id, flight) = active_flight(&mut session);
        let failure = source_failure(asset_id);

        let effect = apply_background_import_failure(
            &mut session,
            flight,
            BackgroundWorkerFailure::Import(failure.clone()),
        );

        let snapshot = session.snapshot();
        assert!(snapshot.console_entries.is_empty());
        assert_eq!(snapshot.diagnostics.len(), 1);
        assert_eq!(console_entries_with_diagnostics(&snapshot).len(), 1);
        assert_eq!(snapshot.diagnostics[0].message, failure.to_string());
        assert_eq!(
            snapshot.diagnostics[0].scope,
            EditorDiagnosticScope::Asset {
                asset_id: asset_id.to_string(),
                asset_path: "assets/changed.test".to_string(),
            }
        );
        assert_eq!(
            session
                .jobs()
                .iter()
                .find(|job| job.id == job_id)
                .expect("failed import job")
                .status,
            EditorJobStatus::Failed
        );
        assert_eq!(
            effect.refresh_hints,
            vec![
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::Jobs
            ]
        );
        assert!(effect.retry_batch.is_some());
    }

    #[test]
    fn unscoped_and_infrastructure_failures_each_log_once() {
        let mut project_session = EditorSession::new();
        let (_, project_flight) = active_flight(&mut project_session);

        let project_effect = apply_background_import_failure(
            &mut project_session,
            project_flight,
            BackgroundWorkerFailure::Import(project_failure()),
        );

        let project_snapshot = project_session.snapshot();
        assert!(project_snapshot.diagnostics.is_empty());
        assert_eq!(project_snapshot.console_entries.len(), 1);
        assert_eq!(console_entries_with_diagnostics(&project_snapshot).len(), 1);
        assert_eq!(
            project_effect.refresh_hints,
            vec![EditorRefreshHint::Console, EditorRefreshHint::Jobs]
        );

        let mut infrastructure_session = EditorSession::new();
        let (_, infrastructure_flight) = active_flight(&mut infrastructure_session);

        let infrastructure_effect = apply_background_import_failure(
            &mut infrastructure_session,
            infrastructure_flight,
            BackgroundWorkerFailure::Infrastructure("coordinator channel closed".to_string()),
        );

        let infrastructure_snapshot = infrastructure_session.snapshot();
        assert!(infrastructure_snapshot.diagnostics.is_empty());
        assert_eq!(infrastructure_snapshot.console_entries.len(), 1);
        assert_eq!(
            console_entries_with_diagnostics(&infrastructure_snapshot).len(),
            1
        );
        assert_eq!(
            infrastructure_snapshot.console_entries[0].message,
            "Auto-import worker failed: coordinator channel closed"
        );
        assert_eq!(
            infrastructure_effect.refresh_hints,
            vec![EditorRefreshHint::Console, EditorRefreshHint::Jobs]
        );
    }

    #[test]
    fn cancelled_terminal_preserves_import_diagnostics_without_adding_console_history() {
        let asset_id = AssetId::new();
        let mut session = session_with_asset(asset_id);
        assert!(session.report_import_failure(&source_failure(asset_id)));
        let (job_id, flight) = active_flight(&mut session);

        let effect = apply_background_import_terminal(
            &mut session,
            flight,
            BackgroundImportResult::Cancelled,
        );

        let snapshot = session.snapshot();
        assert!(snapshot.console_entries.is_empty());
        assert_eq!(snapshot.diagnostics.len(), 1);
        assert_eq!(console_entries_with_diagnostics(&snapshot).len(), 1);
        assert_eq!(
            session
                .jobs()
                .iter()
                .find(|job| job.id == job_id)
                .expect("cancelled import job")
                .status,
            EditorJobStatus::Cancelled
        );
        assert_eq!(effect.refresh_hints, vec![EditorRefreshHint::Jobs]);
        assert!(effect.retry_batch.is_some());
    }
}
