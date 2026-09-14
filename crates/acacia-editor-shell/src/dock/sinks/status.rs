use acacia_editor::state::EditorPanelSnapshot;
use slint::SharedString;

use super::{vec_model, PanelSurfaces};
use acacia_editor::presentation::assets::asset_state_label;

pub(super) fn set_project(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let bridge = surfaces.bridge();
    bridge.set_project_name(project_label(snapshot));
    set_data_asset_types(surfaces, snapshot);
}

/// Mirror the harvested data-asset type names into the bridge model that drives
/// the "New Data Asset" menu. Refreshed on every Project/Assets sync so a
/// freshly built schema populates the picker without a manual reload.
pub(super) fn set_data_asset_types(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let bridge = surfaces.bridge();
    let rows: Vec<SharedString> = snapshot
        .data_asset_types
        .iter()
        .map(|name| SharedString::from(name.as_str()))
        .collect();
    bridge.set_data_asset_types(vec_model(rows));
}

pub(super) fn set_history(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let bridge = surfaces.bridge();
    bridge.set_can_save(snapshot.can_save_world);
    bridge.set_can_undo(snapshot.can_undo);
    bridge.set_can_redo(snapshot.can_redo);
    bridge.set_undo_label(SharedString::from(snapshot.undo_label.as_str()));
    bridge.set_redo_label(SharedString::from(snapshot.redo_label.as_str()));
}

pub(super) fn set_viewport_status(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let bridge = surfaces.bridge();
    bridge.set_viewport_status(SharedString::from(snapshot.viewport_status.as_str()));
}

/// Mirror whether a world node is currently selected. Drives the enabled state
/// of the selection-dependent hierarchy/inspector actions in the UI.
pub(super) fn set_selection(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let bridge = surfaces.bridge();
    bridge.set_has_selection(!snapshot.selected_node_id.is_empty());
    let create_target_dimension = snapshot
        .nodes
        .iter()
        .find(|node| node.id == snapshot.selected_node_id)
        .map(|node| node.dimension().as_serialized_key())
        .unwrap_or("");
    bridge.set_create_target_dimension(SharedString::from(create_target_dimension));
}

/// Mirror whether an asset is currently selected and expose its name. Drives the
/// enabled state of the selection-dependent asset actions and seeds the inspector
/// header's Labels/State fields. The snapshot has no `selected_asset_name`, so it
/// is derived here by matching the selected id against the asset list.
pub(super) fn set_asset_selection(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let bridge = surfaces.bridge();
    bridge.set_has_asset_selection(!snapshot.selected_asset_id.is_empty());
    let fields = selected_asset_fields(snapshot);
    bridge.set_selected_asset_name(SharedString::from(fields.name.as_str()));
    bridge.set_selected_asset_kind(SharedString::from(fields.kind.as_str()));
    bridge.set_selected_asset_path(SharedString::from(fields.path.as_str()));
    bridge.set_selected_asset_state(SharedString::from(fields.state.as_str()));
    bridge.set_selected_asset_labels(SharedString::from(fields.labels.as_str()));
}

/// The selected-asset strings surfaced in the inspector header (Labels / State /
/// path) and the asset preview. The snapshot
/// has no precomputed `selected_asset_*`, so each is derived here by matching
/// the selected id against the asset list; everything is empty when nothing
/// matches. `labels` joins the asset's normalized labels with ", ".
#[derive(Default)]
pub(super) struct SelectedAssetFields {
    pub(super) name: String,
    pub(super) kind: String,
    pub(super) path: String,
    pub(super) state: String,
    pub(super) labels: String,
}

pub(super) fn selected_asset_fields(snapshot: &EditorPanelSnapshot) -> SelectedAssetFields {
    snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .map(|asset| SelectedAssetFields {
            name: asset.name.clone(),
            kind: asset.kind.clone(),
            path: asset.path.clone(),
            state: asset_state_label(&asset.lifecycle_state).to_string(),
            labels: asset.labels.join(", "),
        })
        .unwrap_or_default()
}

/// Project name decorated with a dirty marker so the chrome reflects unsaved
/// edits without a dedicated property.
fn project_label(snapshot: &EditorPanelSnapshot) -> SharedString {
    if snapshot.is_project_dirty {
        SharedString::from(format!("{} *", snapshot.project_name))
    } else {
        SharedString::from(snapshot.project_name.as_str())
    }
}
