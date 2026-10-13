use super::*;
use acacia_asset::Sha256Digest;
use acacia_core::AssetId;
use acacia_import::{ArtifactChange, ArtifactChangeKind};

fn outcome(executed: bool, artifact_kinds: &[ArtifactChangeKind]) -> ImportOutcome {
    let asset_id = AssetId::from_uuid(uuid::Uuid::from_u128(0x51));
    ImportOutcome {
        asset_id,
        importer_id: "test".to_string(),
        source_path: "assets/model.gltf".to_string(),
        executed,
        artifacts: artifact_kinds
            .iter()
            .map(|kind| ArtifactChange {
                kind: *kind,
                asset_id,
                subasset: None,
                type_name: "acacia.mesh".to_string(),
                output_path: std::path::PathBuf::from("artifacts/model.acacia"),
                object_sha256: Sha256Digest::from_bytes([0u8; 32]),
                dependencies: Vec::new(),
            })
            .collect(),
    }
}

#[test]
fn an_executed_import_lets_a_reported_error_report_again() {
    let mut state = EditorState::default();
    state.report_error_once("expansion:lapwing", "Expansion failed.", "node-instance");

    state.clear_asset_import_diagnostics_for_outcomes(&[outcome(true, &[])]);
    state.report_error_once("expansion:lapwing", "Expansion failed.", "node-instance");

    assert_eq!(state.console_entries.len(), 2);
}

#[test]
fn an_import_that_changed_an_artifact_lets_a_reported_error_report_again() {
    let mut state = EditorState::default();
    state.report_error_once("expansion:lapwing", "Expansion failed.", "node-instance");

    state.clear_asset_import_diagnostics_for_outcomes(&[outcome(
        false,
        &[ArtifactChangeKind::Updated],
    )]);
    state.report_error_once("expansion:lapwing", "Expansion failed.", "node-instance");

    assert_eq!(state.console_entries.len(), 2);
}

#[test]
fn a_revalidation_only_pass_keeps_a_reported_error_collapsed() {
    let mut state = EditorState::default();
    state.report_error_once("expansion:lapwing", "Expansion failed.", "node-instance");

    state.clear_asset_import_diagnostics_for_outcomes(&[outcome(
        false,
        &[ArtifactChangeKind::Unchanged],
    )]);
    state.report_error_once("expansion:lapwing", "Expansion failed.", "node-instance");

    assert_eq!(state.console_entries.len(), 1);
}

#[test]
fn an_empty_outcome_list_keeps_a_reported_error_collapsed() {
    let mut state = EditorState::default();
    state.report_error_once("expansion:lapwing", "Expansion failed.", "node-instance");

    state.clear_asset_import_diagnostics_for_outcomes(&[]);
    state.report_error_once("expansion:lapwing", "Expansion failed.", "node-instance");

    assert_eq!(state.console_entries.len(), 1);
}
