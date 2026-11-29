use super::*;
use std::path::PathBuf;

use acacia_asset::ImportTarget;
use acacia_core::AssetId;
use acacia_editor::session::{EditorJobKind, EditorJobStatus};
use acacia_editor::state::{
    AssetEntry, EditorDiagnosticScope, EditorState, console_entries_with_diagnostics,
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
    crate::initialize_editor_registry();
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

    let apply = reduce_background_import_apply(result, &outcomes, false);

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
    crate::initialize_editor_registry();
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
            field: None,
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
    crate::initialize_editor_registry();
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

    let effect =
        apply_background_import_terminal(&mut session, flight, BackgroundImportResult::Cancelled);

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

#[test]
fn import_batch_runs_on_postprocess_all_assets_then_raises_changed() {
    crate::initialize_editor_registry();
    use crate::editor_events::EditorEvents;
    use crate::test_support::editor_events::Recorder;

    let session = std::rc::Rc::new(std::cell::RefCell::new(EditorSession::new()));
    let events = EditorEvents::default();
    let code = Recorder::new(&session);
    events.connect(code.clone(), &session.borrow());
    let (_, flight) = active_flight(&mut session.borrow_mut());
    let outcomes = vec![changed_outcome()];

    let effect = apply_background_import_terminal(
        &mut session.borrow_mut(),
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
    events.postprocess_assets(effect.changes, &session);
    events.deliver(&session);

    // The postprocessors run first, with no session borrow held; the event
    // follows on the delivery.
    let changes = serde_json::json!([{
        "kind": "imported",
        "asset": outcomes[0].asset_id.to_string(),
        "path": outcomes[0].source_path,
        "oldPath": null,
    }]);
    let heard: Vec<serde_json::Value> = code
        .take()
        .iter()
        .map(|json| serde_json::from_str(json).unwrap())
        .collect();
    assert_eq!(
        heard,
        [
            serde_json::json!({ "stage": "postprocessAllAssets", "changes": changes, "jobs": 1 }),
            serde_json::json!({ "kind": "assetsChanged", "changes": changes }),
        ]
    );
}
