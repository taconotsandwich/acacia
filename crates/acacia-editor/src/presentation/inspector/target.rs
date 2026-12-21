use crate::authoring_source::read_node_asset_nodes;
use crate::presentation::asset_inspector::node_asset_target_asset;
use crate::presentation::assets::{asset_data_type_label, asset_icon, asset_state_label};
use crate::presentation::hierarchy::preorder_indices;
use crate::state::EditorPanelSnapshot;
use std::collections::HashSet;

/// The nodes the Inspector shows, primary first: every selected node while it
/// is unlocked with several selected, else the one node it targets.
pub(crate) fn inspected_node_ids(snapshot: &EditorPanelSnapshot) -> Vec<&str> {
    let primary = std::iter::once(&snapshot.inspector_target_id);
    if snapshot.inspector_selection_count <= 1 || snapshot.inspector_locked {
        return primary.map(String::as_str).collect();
    }
    let mut seen = HashSet::new();
    primary
        .chain(&snapshot.selected_node_ids)
        .map(String::as_str)
        .filter(|id| seen.insert(*id))
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InspectorTarget {
    pub stamp: String,
    pub id: String,
    pub asset_labels: String,
    pub asset_path: String,
    pub asset_state: String,
    pub name: String,
    pub target_type: String,
    pub kind: String,
    pub data_type: String,
    pub icon: String,
    pub source: String,
    pub has_selection: bool,
    pub can_rename: bool,
    pub has_enabled_toggle: bool,
    pub enabled: bool,
}

impl InspectorTarget {
    pub(super) fn from_snapshot(snapshot: &EditorPanelSnapshot, selected_structure_id: &str) -> Self {
        let mut target = Self {
            id: snapshot.inspector_target_id.clone(),
            ..Self::default()
        };
        if snapshot.inspector_target_type == "project-settings" {
            target.has_selection = true;
            target.name = "Project Settings".into();
            target.source = "Project".into();
            target.target_type = "project-settings".into();
            target.enabled = true;
            return target;
        }
        let id = &snapshot.inspector_target_id;
        let authored = snapshot.nodes.iter().find(|node| &node.id == id);
        let node = authored.or_else(|| {
            // A node the running game created is in its world alone.
            snapshot.play_nodes.as_deref()?.iter().find(|node| &node.id == id)
        });
        if let Some(node) = node {
            target.has_selection = true;
            target.name = node.name.clone();
            target.source = if authored.is_some() {
                "World Node"
            } else {
                "Running Node"
            }
            .into();
            target.target_type = "node".into();
            target.can_rename = true;
            target.has_enabled_toggle = true;
            target.enabled = if snapshot.inspector_selection_count > 1 && !snapshot.inspector_locked {
                snapshot.selected_node_ids.iter().all(|selected_id| {
                    snapshot
                        .nodes
                        .iter()
                        .find(|candidate| &candidate.id == selected_id)
                        .or_else(|| {
                            snapshot
                                .play_nodes
                                .as_deref()?
                                .iter()
                                .find(|candidate| &candidate.id == selected_id)
                        })
                        .map(|candidate| candidate.active)
                        .unwrap_or(true)
                })
            } else {
                node.active
            };
            return target;
        }
        if let Some(asset) = node_asset_target_asset(snapshot)
            && let Ok(nodes) = read_node_asset_nodes(&snapshot.project_path, asset)
        {
            let selected = nodes
                .iter()
                .find(|node| node.id == selected_structure_id)
                .or_else(|| preorder_indices(&nodes).first().map(|index| &nodes[*index]));
            if let Some(node) = selected {
                target.has_selection = true;
                target.id = node.id.clone();
                target.name = node.name.clone();
                target.kind = acacia_node::engine::node_dimension_as_serialized_key(node.dimension).into();
                target.icon = "node".into();
                target.source = format!("Node Asset: {}", asset.name);
                target.target_type = "node-asset".into();
                target.enabled = node.active;
                return target;
            }
        }
        if let Some(asset) = snapshot
            .assets
            .iter()
            .find(|asset| asset.id == snapshot.inspector_target_id)
        {
            target.has_selection = true;
            target.name = asset.name.clone();
            target.asset_labels = asset.labels.join(", ");
            target.asset_path = asset.path.clone();
            target.asset_state = asset_state_label(&asset.lifecycle_state).into();
            target.kind = asset.kind.clone();
            target.data_type = asset_data_type_label(asset);
            target.icon = asset_icon(asset).into();
            target.source = "Asset".into();
            target.target_type = "asset".into();
            target.can_rename = true;
            target.enabled = true;
            return target;
        }
        Self {
            target_type: "none".into(),
            ..Self::default()
        }
    }
}
