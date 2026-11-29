use super::{AssetStructureKind, AssetStructurePanel, selected_node_asset_row};
use crate::authoring_source::read_node_asset_nodes;
use crate::presentation::hierarchy::{flatten_hierarchy, hierarchy_issue_summaries};
use crate::state::{AssetEntry, EditorPanelSnapshot, editor_diagnostics_for_nodes};

pub(super) fn node_asset(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) -> AssetStructurePanel {
    let mut panel = panel_for(asset, AssetStructureKind::NodeAsset);
    let nodes = match read_node_asset_nodes(&snapshot.project_path, asset) {
        Ok(nodes) => nodes,
        Err(message) => {
            panel.status = message;
            return panel;
        }
    };
    let selection = &snapshot.presentation.structure_selection;
    panel.selected_id = selected_node_asset_row(
        &nodes,
        &selection.asset_id,
        &asset.id,
        &selection.element_id,
    );
    let selected_ids = nodes
        .iter()
        .filter(|node| node.id == panel.selected_id)
        .map(|node| node.id.clone())
        .collect();
    let diagnostics = editor_diagnostics_for_nodes(
        &nodes,
        snapshot
            .component_manifest_available
            .then_some(snapshot.component_descriptors.as_slice()),
        &snapshot.script_behaviors,
        snapshot.script_behavior_discovery_error.as_deref(),
    );
    let view = &snapshot.presentation.asset_structure;
    panel.rows = flatten_hierarchy(
        &nodes,
        &panel.selected_id,
        &view.collapsed,
        &selected_ids,
        &view.filter,
        &hierarchy_issue_summaries(&diagnostics),
    );
    if nodes.is_empty() {
        panel.status = "Node asset contains no local nodes.".into();
    }
    panel
}

fn panel_for(asset: &AssetEntry, kind: AssetStructureKind) -> AssetStructurePanel {
    AssetStructurePanel {
        asset_id: asset.id.clone(),
        name: asset.name.clone(),
        kind,
        ..AssetStructurePanel::default()
    }
}
