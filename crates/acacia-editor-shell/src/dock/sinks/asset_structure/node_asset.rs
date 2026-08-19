use std::collections::HashSet;
use std::path::Path;

use acacia_editor::state::{editor_diagnostics_for_nodes, AssetEntry, EditorPanelSnapshot, Node};
use slint::SharedString;

use crate::HierarchyRow;

use super::super::hierarchy::{flatten_hierarchy, hierarchy_issue_summaries};
use super::super::{id_set, vec_model, PanelSurfaces};
use super::project_source_file;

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

    match read_node_asset_nodes(snapshot, asset) {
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
                &id_set(&structure.get_asset_structure_collapsed()),
                &selected_ids,
                structure.get_asset_structure_filter().as_str(),
                &issue_summaries,
            );
            structure.set_asset_structure_rows(vec_model(rows));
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

pub fn is_node_asset(asset: &AssetEntry) -> bool {
    asset.kind == "acacia.node.nodeasset" || node_asset_source_path(&asset.path).is_some()
}

fn node_asset_source_path(path: &str) -> Option<String> {
    let source = path.split_once('#').map(|(file, _)| file).unwrap_or(path);
    let ext = Path::new(source)
        .extension()
        .and_then(|value| value.to_str())?;
    matches!(ext, "acacia").then(|| source.to_string())
}

pub fn read_node_asset_nodes(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) -> Result<Vec<Node>, String> {
    let source = node_asset_source_path(&asset.path)
        .ok_or_else(|| format!("Asset {} is not a Node asset source.", asset.id))?;
    let source_file = project_source_file(&snapshot.project_path, &source)
        .ok_or_else(|| format!("Node asset source '{source}' was not found."))?;
    let content = std::fs::read_to_string(&source_file)
        .map_err(|err| format!("Failed to read {}: {err}", source_file.display()))?;
    let node_file = acacia_node::parse_node_file(&content).map_err(|err| err.to_string())?;
    let format_version = node_file.header.format_version;
    Ok(node_file
        .nodes
        .into_iter()
        .map(|node| Node::from_node_data(node, format_version))
        .collect())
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
