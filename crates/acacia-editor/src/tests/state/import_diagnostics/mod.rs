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

#[test]
fn an_import_failure_about_a_field_keeps_it_on_the_asset_diagnostic() {
    let mut state = EditorState::default();
    let asset = AssetEntry::new("clip-id", "clip", "Data", "assets/clip.acaciadata");
    let failure = acacia_import::ImportFailure::new(
        acacia_import::ImportFailurePhase::Analysis,
        acacia_import::ImportFailureKind::ImporterRejected,
        acacia_asset::ImportTarget::default(),
        acacia_import::ImportFailureContext::Source {
            source_path: asset.path.clone(),
            source_key: None,
            asset_id: None,
            importer_id: Some("acaciadata".to_string()),
        },
        "import error: frames[2].sprite: 'project://assets/hero.png' names no asset",
    )
    .unwrap();

    state.set_asset_import_diagnostic(&asset, &failure);
    assert_eq!(
        state
            .asset_import_diagnostics()
            .next()
            .unwrap()
            .asset_field(),
        None
    );

    state.set_asset_import_diagnostic(&asset, &failure.with_field("frames[2].sprite"));
    let diagnostic = state.asset_import_diagnostics().next().unwrap();
    assert_eq!(diagnostic.asset_field(), Some("frames[2].sprite"));
    assert_eq!(diagnostic.asset_path(), Some("assets/clip.acaciadata"));
}
