use std::collections::HashSet;
use std::path::{Path, PathBuf};

use acacia_editor::state::{editor_diagnostics_for_nodes, AssetEntry, EditorPanelSnapshot, Node};
use slint::SharedString;

use crate::{EditorBridge, HierarchyRow};

use super::hierarchy::{flatten_hierarchy, hierarchy_issue_summaries};
#[cfg(feature = "editor-package-acacia-ui")]
use super::ui_document::{is_ui_document_asset, read_ui_document_outline};
use super::{id_set, vec_model};

pub(super) fn set_asset_structure(bridge: &EditorBridge, snapshot: &EditorPanelSnapshot) {
    let Some(asset) = selected_asset(snapshot) else {
        clear_asset_structure(bridge, "Select an asset to inspect its structure.");
        return;
    };

    if is_node_asset(asset) {
        set_node_asset_structure(bridge, snapshot, asset);
    } else if cfg!(feature = "editor-package-acacia-ui") && is_ui_document_asset_cfg(asset) {
        #[cfg(feature = "editor-package-acacia-ui")]
        set_ui_document_structure(bridge, snapshot, asset);
    } else if cfg!(feature = "editor-package-acacia-ui") && is_css_stylesheet_asset_cfg(asset) {
        #[cfg(feature = "editor-package-acacia-ui")]
        set_css_stylesheet_structure(bridge, snapshot, asset);
    } else {
        clear_asset_structure(bridge, asset_structure_empty_message());
    }
}

#[cfg(feature = "editor-package-acacia-ui")]
fn is_ui_document_asset_cfg(asset: &AssetEntry) -> bool {
    is_ui_document_asset(asset)
}

#[cfg(not(feature = "editor-package-acacia-ui"))]
fn is_ui_document_asset_cfg(_asset: &AssetEntry) -> bool {
    false
}

#[cfg(feature = "editor-package-acacia-ui")]
fn is_css_stylesheet_asset_cfg(asset: &AssetEntry) -> bool {
    is_css_stylesheet_asset(asset)
}

#[cfg(not(feature = "editor-package-acacia-ui"))]
fn is_css_stylesheet_asset_cfg(_asset: &AssetEntry) -> bool {
    false
}

#[cfg(feature = "editor-package-acacia-ui")]
fn asset_structure_empty_message() -> &'static str {
    "Select a Node asset, UI document, or CSS stylesheet."
}

#[cfg(not(feature = "editor-package-acacia-ui"))]
fn asset_structure_empty_message() -> &'static str {
    "Select a Node asset to inspect its structure."
}

fn clear_asset_structure(bridge: &EditorBridge, status: &str) {
    bridge.set_asset_structure_rows(vec_model(Vec::<HierarchyRow>::new()));
    bridge.set_asset_structure_target_name(SharedString::new());
    bridge.set_asset_structure_status(SharedString::from(status));
    bridge.set_asset_structure_kind(SharedString::new());
    bridge.set_asset_structure_selected_asset_id(SharedString::new());
    bridge.set_asset_structure_selected_id(SharedString::new());
    bridge.set_asset_structure_authorable(false);
}

fn set_node_asset_structure(
    bridge: &EditorBridge,
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) {
    let requested_asset_id = bridge.get_asset_structure_selected_asset_id().to_string();
    bridge.set_asset_structure_selected_asset_id(SharedString::from(asset.id.as_str()));
    bridge.set_asset_structure_target_name(SharedString::from(asset.name.as_str()));
    bridge.set_asset_structure_kind(SharedString::from("Node Asset"));
    bridge.set_asset_structure_authorable(false);

    match read_node_asset_nodes(snapshot, asset) {
        Ok(nodes) => {
            let selected = selected_node_asset_row(
                &nodes,
                requested_asset_id.as_str(),
                asset.id.as_str(),
                bridge.get_asset_structure_selected_id().as_str(),
            );
            bridge.set_asset_structure_selected_id(SharedString::from(selected.as_str()));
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
                &id_set(&bridge.get_asset_structure_collapsed()),
                &selected_ids,
                bridge.get_asset_structure_filter().as_str(),
                &issue_summaries,
            );
            bridge.set_asset_structure_rows(vec_model(rows));
            bridge.set_asset_structure_status(SharedString::from(if nodes.is_empty() {
                "Node asset contains no local nodes."
            } else {
                ""
            }));
        }
        Err(message) => {
            bridge.set_asset_structure_rows(vec_model(Vec::<HierarchyRow>::new()));
            bridge.set_asset_structure_selected_id(SharedString::new());
            bridge.set_asset_structure_status(SharedString::from(message.as_str()));
        }
    }
}

#[cfg(feature = "editor-package-acacia-ui")]
fn set_ui_document_structure(
    bridge: &EditorBridge,
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) {
    let requested_asset_id = bridge.get_asset_structure_selected_asset_id().to_string();
    bridge.set_asset_structure_selected_asset_id(SharedString::from(asset.id.as_str()));
    bridge.set_asset_structure_target_name(SharedString::from(asset.name.as_str()));
    bridge.set_asset_structure_kind(SharedString::from("UI Document"));

    match read_ui_document_outline(snapshot, asset) {
        Ok(outline) => {
            bridge.set_asset_structure_authorable(true);
            let selected = selected_ui_structure_row(
                &outline,
                requested_asset_id.as_str(),
                asset.id.as_str(),
                bridge.get_asset_structure_selected_id().as_str(),
            );
            bridge.set_asset_structure_selected_id(SharedString::from(selected.as_str()));
            bridge.set_ui_document_selected_asset_id(SharedString::from(asset.id.as_str()));
            bridge.set_ui_document_selected_element_id(SharedString::from(selected.as_str()));
            let rows = flatten_ui_structure(
                &outline,
                selected.as_str(),
                &id_set(&bridge.get_asset_structure_collapsed()),
                bridge.get_asset_structure_filter().as_str(),
            );
            bridge.set_asset_structure_rows(vec_model(rows));
            bridge.set_asset_structure_status(SharedString::from(if outline.is_empty() {
                "UI document contains no authored elements."
            } else {
                ""
            }));
        }
        Err(message) => {
            bridge.set_asset_structure_rows(vec_model(Vec::<HierarchyRow>::new()));
            bridge.set_asset_structure_selected_id(SharedString::new());
            bridge.set_asset_structure_authorable(false);
            bridge.set_asset_structure_status(SharedString::from(message.as_str()));
        }
    }
}

#[cfg(feature = "editor-package-acacia-ui")]
fn set_css_stylesheet_structure(
    bridge: &EditorBridge,
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) {
    let requested_asset_id = bridge.get_asset_structure_selected_asset_id().to_string();
    bridge.set_asset_structure_selected_asset_id(SharedString::from(asset.id.as_str()));
    bridge.set_asset_structure_target_name(SharedString::from(asset.name.as_str()));
    bridge.set_asset_structure_kind(SharedString::from("CSS Stylesheet"));
    bridge.set_asset_structure_authorable(false);

    match read_css_asset_source(snapshot, asset) {
        Ok((_source_file, css)) => {
            let rules = acacia_editor::ui_document::stylesheet_rules(&css);
            let selected = selected_css_structure_row(
                &rules,
                requested_asset_id.as_str(),
                asset.id.as_str(),
                bridge.get_asset_structure_selected_id().as_str(),
            );
            bridge.set_asset_structure_selected_id(SharedString::from(selected.as_str()));
            let rows = flatten_css_structure(
                &rules,
                selected.as_str(),
                &id_set(&bridge.get_asset_structure_collapsed()),
                bridge.get_asset_structure_filter().as_str(),
            );
            bridge.set_asset_structure_rows(vec_model(rows));
            bridge.set_asset_structure_status(SharedString::from(if rules.is_empty() {
                "CSS stylesheet contains no rules."
            } else {
                ""
            }));
        }
        Err(message) => {
            bridge.set_asset_structure_rows(vec_model(Vec::<HierarchyRow>::new()));
            bridge.set_asset_structure_selected_id(SharedString::new());
            bridge.set_asset_structure_status(SharedString::from(message.as_str()));
        }
    }
}

pub(super) fn selected_asset(snapshot: &EditorPanelSnapshot) -> Option<&AssetEntry> {
    snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
}

pub(super) fn is_node_asset(asset: &AssetEntry) -> bool {
    asset.kind == "Node" || node_asset_source_path(&asset.path).is_some()
}

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn is_css_stylesheet_asset(asset: &AssetEntry) -> bool {
    asset.kind == "CSS" || css_stylesheet_source_path(&asset.path).is_some()
}

fn node_asset_source_path(path: &str) -> Option<String> {
    let source = path.split_once('#').map(|(file, _)| file).unwrap_or(path);
    let ext = Path::new(source)
        .extension()
        .and_then(|value| value.to_str())?;
    matches!(ext, "acacia").then(|| source.to_string())
}

#[cfg(feature = "editor-package-acacia-ui")]
fn css_stylesheet_source_path(path: &str) -> Option<String> {
    let source = path.split_once('#').map(|(file, _)| file).unwrap_or(path);
    let ext = Path::new(source)
        .extension()
        .and_then(|value| value.to_str())?;
    matches!(ext, "css").then(|| source.to_string())
}

pub(super) fn read_node_asset_nodes(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) -> Result<Vec<Node>, String> {
    let source = node_asset_source_path(&asset.path)
        .ok_or_else(|| format!("Asset {} is not a Node asset source.", asset.id))?;
    let source_file = project_source_file(&snapshot.project_path, &source)
        .ok_or_else(|| format!("Node asset source '{source}' was not found."))?;
    let content = std::fs::read_to_string(&source_file)
        .map_err(|err| format!("Failed to read {}: {err}", source_file.display()))?;
    let node_file: acacia_node::NodeFile =
        toml::from_str(&content).map_err(|err| err.to_string())?;
    let format_version = node_file.header.format_version;
    Ok(node_file
        .nodes
        .into_iter()
        .map(|node| Node::from_node_data(node, format_version))
        .collect())
}

fn project_source_file(project_path: &str, source: &str) -> Option<PathBuf> {
    let project_dir = Path::new(project_path);
    for candidate in [
        project_dir.join(source),
        project_dir.join("assets").join(source),
    ] {
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub(super) fn selected_node_asset_row(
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

#[cfg(feature = "editor-package-acacia-ui")]
fn selected_ui_structure_row(
    outline: &[acacia_editor::ui_document::UiDocumentOutlineRow],
    requested_asset_id: &str,
    asset_id: &str,
    requested_element_id: &str,
) -> String {
    if requested_asset_id == asset_id && outline.iter().any(|row| row.id == requested_element_id) {
        return requested_element_id.to_string();
    }
    String::new()
}

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn flatten_ui_structure(
    outline: &[acacia_editor::ui_document::UiDocumentOutlineRow],
    selected_element_id: &str,
    collapsed: &HashSet<String>,
    filter: &str,
) -> Vec<HierarchyRow> {
    let filter = filter.trim().to_lowercase();
    let mut rows = Vec::new();

    if !filter.is_empty() {
        for outline_row in outline {
            if !ui_document_outline_matches(outline_row, filter.as_str()) {
                continue;
            }
            let row_index = rows.len() as i32;
            rows.push(ui_structure_row(
                outline_row,
                selected_element_id,
                0,
                true,
                row_index,
            ));
        }
        return rows;
    }

    let mut hidden_depth: Option<i32> = None;
    for outline_row in outline {
        if hidden_depth.is_some_and(|depth| outline_row.depth > depth) {
            continue;
        }
        if hidden_depth.is_some_and(|depth| outline_row.depth <= depth) {
            hidden_depth = None;
        }

        let expanded = !collapsed.contains(&outline_row.id);
        let row_index = rows.len() as i32;
        rows.push(ui_structure_row(
            outline_row,
            selected_element_id,
            outline_row.depth,
            expanded,
            row_index,
        ));
        if outline_row.has_children && !expanded {
            hidden_depth = Some(outline_row.depth);
        }
    }
    rows
}

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn read_css_asset_source(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) -> Result<(PathBuf, String), String> {
    let source = css_stylesheet_source_path(&asset.path)
        .ok_or_else(|| format!("Asset {} is not a CSS stylesheet source.", asset.id))?;
    let source_file = project_source_file(&snapshot.project_path, &source)
        .ok_or_else(|| format!("CSS stylesheet source '{source}' was not found."))?;
    let css = std::fs::read_to_string(&source_file)
        .map_err(|err| format!("Failed to read {}: {err}", source_file.display()))?;
    Ok((source_file, css))
}

#[cfg(feature = "editor-package-acacia-ui")]
fn selected_css_structure_row(
    rules: &[acacia_editor::ui_document::UiStylesheetRule],
    requested_asset_id: &str,
    asset_id: &str,
    requested_id: &str,
) -> String {
    if requested_asset_id == asset_id && css_structure_id_exists(rules, requested_id) {
        return requested_id.to_string();
    }
    (!rules.is_empty())
        .then(|| "selector:0".to_string())
        .unwrap_or_default()
}

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn css_structure_id_exists(
    rules: &[acacia_editor::ui_document::UiStylesheetRule],
    id: &str,
) -> bool {
    if let Some(rule) = id
        .strip_prefix("selector:")
        .and_then(|value| value.parse::<usize>().ok())
    {
        return rule < rules.len();
    }
    if let Some(rest) = id.strip_prefix("decl:") {
        let mut parts = rest.split(':');
        let Some(rule) = parts.next().and_then(|value| value.parse::<usize>().ok()) else {
            return false;
        };
        let Some(decl) = parts.next().and_then(|value| value.parse::<usize>().ok()) else {
            return false;
        };
        return parts.next().is_none()
            && rules
                .get(rule)
                .is_some_and(|rule| decl < rule.declarations.len());
    }
    false
}

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn flatten_css_structure(
    rules: &[acacia_editor::ui_document::UiStylesheetRule],
    selected_id: &str,
    collapsed: &HashSet<String>,
    filter: &str,
) -> Vec<HierarchyRow> {
    let filter = filter.trim().to_lowercase();
    let mut rows = Vec::new();
    for (rule_index, rule) in rules.iter().enumerate() {
        let rule_id = format!("selector:{rule_index}");
        let rule_matches = filter.is_empty() || rule.selector.to_lowercase().contains(&filter);
        let matching_decls = rule
            .declarations
            .iter()
            .enumerate()
            .filter(|(_, declaration)| {
                filter.is_empty()
                    || declaration.property.to_lowercase().contains(&filter)
                    || declaration.value.to_lowercase().contains(&filter)
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        if !rule_matches && matching_decls.is_empty() {
            continue;
        }

        let expanded = !collapsed.contains(&rule_id);
        let row_index = rows.len() as i32;
        rows.push(css_structure_row(
            rule_id.as_str(),
            rule.selector.as_str(),
            0,
            selected_id,
            row_index,
            !rule.declarations.is_empty(),
            expanded,
        ));

        if expanded || !filter.is_empty() {
            let declaration_indices = if filter.is_empty() {
                (0..rule.declarations.len()).collect::<Vec<_>>()
            } else {
                matching_decls
            };
            for decl_index in declaration_indices {
                let Some(declaration) = rule.declarations.get(decl_index) else {
                    continue;
                };
                let id = format!("decl:{rule_index}:{decl_index}");
                let name = format!("{}: {}", declaration.property, declaration.value);
                let row_index = rows.len() as i32;
                rows.push(css_structure_row(
                    id.as_str(),
                    name.as_str(),
                    1,
                    selected_id,
                    row_index,
                    false,
                    true,
                ));
            }
        }
    }
    rows
}

#[cfg(feature = "editor-package-acacia-ui")]
fn css_structure_row(
    id: &str,
    name: &str,
    depth: i32,
    selected_id: &str,
    index: i32,
    has_children: bool,
    expanded: bool,
) -> HierarchyRow {
    HierarchyRow {
        id: SharedString::from(id),
        name: SharedString::from(name),
        depth,
        selected: id == selected_id,
        index,
        has_children,
        expanded,
        active: true,
        script_count: 0,
        issue_count: 0,
        issue_tooltip: SharedString::new(),
    }
}

#[cfg(feature = "editor-package-acacia-ui")]
fn ui_document_outline_matches(
    row: &acacia_editor::ui_document::UiDocumentOutlineRow,
    filter: &str,
) -> bool {
    row.label.to_lowercase().contains(filter)
        || row.text.to_lowercase().contains(filter)
        || row.tag.to_lowercase().contains(filter)
        || row.classes.to_lowercase().contains(filter)
}

#[cfg(feature = "editor-package-acacia-ui")]
fn ui_structure_row(
    outline: &acacia_editor::ui_document::UiDocumentOutlineRow,
    selected_element_id: &str,
    depth: i32,
    expanded: bool,
    index: i32,
) -> HierarchyRow {
    HierarchyRow {
        id: SharedString::from(outline.id.as_str()),
        name: SharedString::from(outline.label.as_str()),
        depth,
        selected: outline.id == selected_element_id,
        index,
        has_children: outline.has_children,
        expanded,
        active: true,
        script_count: 0,
        issue_count: 0,
        issue_tooltip: SharedString::new(),
    }
}
