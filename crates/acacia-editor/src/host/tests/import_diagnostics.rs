use acacia_core::AssetId;
use acacia_import::{ImportFailure, ImportFailureContext, ImportFailureKind, ImportFailurePhase};

use super::*;
use crate::state::AssetEntry;

#[test]
fn headless_snapshot_projects_asset_import_diagnostic_scope() {
    let project = tempfile::tempdir().unwrap();
    let asset_id = AssetId::new();
    let asset_path = "assets/projected.test";
    let mut state = EditorState::default();
    state.set_project(
        "Import diagnostics",
        project.path().to_string_lossy(),
        "Ready",
    );
    state.set_assets(vec![AssetEntry::new(
        asset_id.to_string(),
        "Projected",
        "TestAsset",
        asset_path,
    )]);
    state.clear_console();
    let mut session = EditorSession::from_state(state);
    let failure = ImportFailure::new(
        ImportFailurePhase::Analysis,
        ImportFailureKind::ImporterRejected,
        acacia_asset::ImportTarget::editor(),
        ImportFailureContext::Source {
            source_path: asset_path.to_string(),
            source_key: Some(acacia_asset::AssetKey::project(asset_path).unwrap()),
            asset_id: Some(asset_id),
            importer_id: Some("test.importer".to_string()),
        },
        "projected import failure",
    )
    .unwrap();
    assert!(session.report_import_failure(&failure));
    let mut host = EditorFixture::with_session(session);

    let response = host.dispatch(EditorHostRequest::new("Acacia.Editor.Headless.Snapshot"));

    assert!(response.is_success());
    let value = response.value.unwrap();
    assert_eq!(list_field(&value, "diagnostics").len(), 1);
    assert!(list_field(&value, "nodeDiagnostics").is_empty());
    assert_eq!(list_field(&value, "consoleEntries").len(), 1);
    let diagnostic = &list_field(&value, "diagnostics")[0];
    assert_eq!(string_field(diagnostic, "code"), "AssetImportFailed");
    assert_eq!(string_field(diagnostic, "scope"), "Asset");
    assert_eq!(string_field(diagnostic, "assetId"), asset_id.to_string());
    assert_eq!(string_field(diagnostic, "assetPath"), asset_path);
    assert_eq!(string_field(diagnostic, "nodeId"), "");
}
