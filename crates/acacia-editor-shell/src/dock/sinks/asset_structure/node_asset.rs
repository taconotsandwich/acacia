use acacia_editor::authoring_source::read_node_asset_nodes;
use std::collections::HashSet;

use acacia_editor::state::{editor_diagnostics_for_nodes, AssetEntry, EditorPanelSnapshot, Node};
use slint::SharedString;

use crate::HierarchyRow;

use super::super::{vec_model, PanelSurfaces};
use acacia_editor::presentation::hierarchy::{flatten_hierarchy, hierarchy_issue_summaries};

pub fn set_node_asset_structure(
    surfaces: &PanelSurfaces,
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) {
    let structure = surfaces.asset_structure();
    let requested_asset_id = structure
        .get_asset_structure_selected_asset_id()
        .to_string();
    structure.set_asset_structure_selected_asset_id(SharedString::from(asset.id.as_str()));
    structure.set_asset_structure_target_name(SharedString::from(asset.name.as_str()));
    structure.set_asset_structure_kind(SharedString::from("Node Asset"));
    structure.set_asset_structure_authorable(false);

    match read_node_asset_nodes(&snapshot.project_path, asset) {
        Ok(nodes) => {
            let selected = selected_node_asset_row(
                &nodes,
                requested_asset_id.as_str(),
                asset.id.as_str(),
                structure.get_asset_structure_selected_id().as_str(),
            );
            structure.set_asset_structure_selected_id(SharedString::from(selected.as_str()));
            let mut selected_ids = HashSet::new();
            if !selected.is_empty() {
                selected_ids.insert(selected.clone());
            }
            let diagnostics = editor_diagnostics_for_nodes(
                &nodes,
                snapshot
                    .component_manifest_available
                    .then_some(snapshot.component_descriptors.as_slice()),
                &snapshot.script_behaviors,
                snapshot.script_behavior_discovery_error.as_deref(),
            );
            let issue_summaries = hierarchy_issue_summaries(&diagnostics);
            let rows = flatten_hierarchy(
                &nodes,
                selected.as_str(),
                &snapshot.presentation.asset_structure.collapsed,
                &selected_ids,
                &snapshot.presentation.asset_structure.filter,
                &issue_summaries,
            );
            structure
                .set_asset_structure_rows(vec_model(rows.into_iter().map(Into::into).collect()));
            structure.set_asset_structure_status(SharedString::from(if nodes.is_empty() {
                "Node asset contains no local nodes."
            } else {
                ""
            }));
        }
        Err(message) => {
            structure.set_asset_structure_rows(vec_model(Vec::<HierarchyRow>::new()));
            structure.set_asset_structure_selected_id(SharedString::new());
            structure.set_asset_structure_status(SharedString::from(message.as_str()));
        }
    }
}

pub fn selected_node_asset_row(
    nodes: &[Node],
    requested_asset_id: &str,
    asset_id: &str,
    requested_node_id: &str,
) -> String {
    if requested_asset_id == asset_id && nodes.iter().any(|node| node.id == requested_node_id) {
        return requested_node_id.to_string();
    }
    String::new()
}
