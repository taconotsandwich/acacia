use super::{selected_node_asset_row, AssetStructureKind, AssetStructurePanel};
use crate::authoring_source::read_node_asset_nodes;
use crate::presentation::hierarchy::{flatten_hierarchy, hierarchy_issue_summaries};
use crate::state::{editor_diagnostics_for_nodes, AssetEntry, EditorPanelSnapshot};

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

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn ui_document(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) -> AssetStructurePanel {
    let mut panel = panel_for(asset, AssetStructureKind::UiDocument);
    let outline =
        match crate::authoring_source::read_ui_document_outline(&snapshot.project_path, asset) {
            Ok(outline) => outline,
            Err(message) => {
                panel.status = message;
                return panel;
            }
        };
    panel.authorable = true;
    let selection = &snapshot.presentation.structure_selection;
    panel.selected_id = super::ui_document::selected_ui_structure_row(
        &outline,
        &selection.asset_id,
        &asset.id,
        &selection.element_id,
    );
    panel.selected_html_id = outline
        .iter()
        .find(|row| row.id == panel.selected_id)
        .map(|row| row.html_id.clone())
        .unwrap_or_default();
    let view = &snapshot.presentation.asset_structure;
    panel.rows = super::ui_document::flatten_ui_structure(
        &outline,
        &panel.selected_id,
        &view.collapsed,
        &view.filter,
    );
    if outline.is_empty() {
        panel.status = "UI document contains no authored elements.".into();
    }
    panel
}

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn css_stylesheet(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) -> AssetStructurePanel {
    let mut panel = panel_for(asset, AssetStructureKind::CssStylesheet);
    let css = match crate::authoring_source::read_css_asset_source(&snapshot.project_path, asset) {
        Ok((_, css)) => css,
        Err(message) => {
            panel.status = message;
            return panel;
        }
    };
    let rules = crate::ui_document::stylesheet_rules(&css);
    let selection = &snapshot.presentation.structure_selection;
    panel.selected_id = super::css_stylesheet::selected_css_structure_row(
        &rules,
        &selection.asset_id,
        &asset.id,
        &selection.element_id,
    );
    let view = &snapshot.presentation.asset_structure;
    panel.rows = super::css_stylesheet::flatten_css_structure(
        &rules,
        &panel.selected_id,
        &view.collapsed,
        &view.filter,
    );
    if rules.is_empty() {
        panel.status = "CSS stylesheet contains no rules.".into();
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
