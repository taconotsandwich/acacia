use std::collections::{HashMap, HashSet};

use acacia_editor::state::{EditorDiagnostic, EditorPanelSnapshot, Node};
use slint::{Model, ModelRc, SharedString};

use super::{id_set, vec_model, PanelSurfaces};
use crate::HierarchyRow;

pub(super) fn set_world_hierarchy(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let panel = surfaces.world_hierarchy();
    // Collapse and filter are panel-owned view state (they survive every command
    // refresh); read them back here when rebuilding the rows. The multi-selection
    // set is NOT view state: it is session-authoritative, so take it from the
    // snapshot the sink is already rendering.
    let collapsed = id_set(&panel.get_world_hierarchy_collapsed());
    let selected_ids: HashSet<String> = snapshot.selected_node_ids.iter().cloned().collect();
    let filter = panel.get_world_hierarchy_filter();
    let issue_summaries = hierarchy_issue_summaries(&snapshot.diagnostics);
    let rows = flatten_hierarchy(
        &snapshot.nodes,
        &snapshot.selected_node_id,
        &collapsed,
        &selected_ids,
        filter.as_str(),
        &issue_summaries,
    );
    panel.set_world_hierarchy_rows(vec_model(rows));
}

pub(super) fn hierarchy_row_name(
    rows: &ModelRc<HierarchyRow>,
    selected_id: &str,
) -> Option<String> {
    if selected_id.is_empty() {
        return None;
    }
    rows.iter()
        .find(|row| row.id == selected_id)
        .map(|row| row.name.to_string())
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct HierarchyIssueSummary {
    count: i32,
    tooltip: String,
}

pub(super) fn hierarchy_issue_summaries(
    diagnostics: &[EditorDiagnostic],
) -> HashMap<String, HierarchyIssueSummary> {
    let mut grouped: HashMap<String, Vec<&EditorDiagnostic>> = HashMap::new();
    for diagnostic in diagnostics {
        if let Some(node_id) = diagnostic.node_id() {
            grouped
                .entry(node_id.to_string())
                .or_default()
                .push(diagnostic);
        }
    }
    grouped
        .into_iter()
        .map(|(node_id, diagnostics)| {
            let count = diagnostics.len() as i32;
            let tooltip = match diagnostics.as_slice() {
                [] => String::new(),
                [one] => diagnostic_tooltip(one),
                [first, ..] => format!("{} (+{} more)", diagnostic_tooltip(first), count - 1),
            };
            (node_id, HierarchyIssueSummary { count, tooltip })
        })
        .collect()
}

fn diagnostic_tooltip(diagnostic: &EditorDiagnostic) -> String {
    match &diagnostic.remedy {
        Some(remedy) if !remedy.is_empty() => format!("{} {}", diagnostic.message, remedy),
        _ => diagnostic.message.clone(),
    }
}

/// Classify a node's `Icons.kind-icon` token from its attached components,
/// mirroring the asset browser's `asset_kind_icon` (Rust-side classification,
/// Slint-side image resolution). Checked in a fixed, most-specific-first order
/// against the small set of well-known engine component stable ids; a node
/// with none of them falls back to a script glyph (if it has attached scripts)
/// or the generic node document glyph.
pub(super) fn node_kind_icon_token(node: &Node) -> &'static str {
    const CAMERA: [&str; 2] = ["Camera3D", "Camera2D"];
    const LIGHT: [&str; 3] = ["DirectionalLight3D", "PointLight3D", "SpotLight3D"];
    const MESH: [&str; 2] = ["MeshRenderer3D", "MeshFilter3D"];
    const UI: [&str; 1] = ["UICanvas"];

    let has_any = |names: &[&str]| names.iter().any(|name| node.components.contains_key(*name));

    if has_any(&CAMERA) {
        "photo"
    } else if has_any(&LIGHT) {
        "light-bulb"
    } else if has_any(&MESH) {
        "cube"
    } else if has_any(&UI) {
        "rectangle-group"
    } else if !node.scripts.is_empty() {
        "document-text"
    } else {
        "document"
    }
}

/// Flatten the world-node tree into the rows the hierarchy panel renders.
///
/// With an empty `filter`, this is a pre-order, depth-annotated,
/// order-respecting tree that stops descending into any node in `collapsed`.
/// With a non-empty `filter` it degrades to a flat list of matching nodes
/// (depth 0): a plain substring match on the node name, or an `s:<script>`
/// prefix to match attached script names.
///
/// A row is highlighted when it is the active node (`active_id`) or any member of
/// the multi-selection set (`selected_ids`). The set is session-authoritative and
/// carries the active node as a member (the session invariant), so no gate on
/// "the set contains the active node" is needed: the active node always highlights
/// and the set only ever widens the highlight to its fellow members.
pub(super) fn flatten_hierarchy(
    nodes: &[Node],
    active_id: &str,
    collapsed: &HashSet<String>,
    selected_ids: &HashSet<String>,
    filter: &str,
    issue_summaries: &HashMap<String, HierarchyIssueSummary>,
) -> Vec<HierarchyRow> {
    let is_selected = |id: &str| id == active_id || selected_ids.contains(id);
    let active_in_tree = active_in_tree_by_index(nodes);

    let filter = filter.trim();
    if !filter.is_empty() {
        let filter_lc = filter.to_lowercase();
        let script_query = filter_lc
            .strip_prefix("s:")
            .map(|query| query.trim().to_string());
        let mut rows = Vec::new();
        for index in preorder_indices(nodes) {
            let node = &nodes[index];
            let matches = if let Some(query) = &script_query {
                node.scripts
                    .keys()
                    .any(|script| script.to_lowercase().contains(query.as_str()))
            } else {
                node.name.to_lowercase().contains(filter_lc.as_str())
                    || node
                        .scripts
                        .keys()
                        .any(|script| script.to_lowercase().contains(filter_lc.as_str()))
            };
            if matches {
                let row_index = rows.len() as i32;
                let issues = issue_summaries.get(&node.id).cloned().unwrap_or_default();
                rows.push(HierarchyRow {
                    id: SharedString::from(node.id.as_str()),
                    name: SharedString::from(node.name.as_str()),
                    depth: 0,
                    selected: is_selected(&node.id),
                    index: row_index,
                    has_children: false,
                    expanded: true,
                    active: active_in_tree.get(&index).copied().unwrap_or(node.active),
                    script_count: node.scripts.len() as i32,
                    issue_count: issues.count,
                    issue_tooltip: SharedString::from(issues.tooltip.as_str()),
                    icon_token: SharedString::from(node_kind_icon_token(node)),
                });
            }
        }
        return rows;
    }

    let mut rows = Vec::with_capacity(nodes.len());
    let mut stack: Vec<(usize, i32)> = root_indices_sorted(nodes)
        .into_iter()
        .rev()
        .map(|index| (index, 0))
        .collect();

    while let Some((index, depth)) = stack.pop() {
        let node = &nodes[index];
        let children = child_indices_sorted(nodes, &node.id);
        let has_children = !children.is_empty();
        let expanded = !collapsed.contains(&node.id);
        let row_index = rows.len() as i32;
        let issues = issue_summaries.get(&node.id).cloned().unwrap_or_default();
        rows.push(HierarchyRow {
            id: SharedString::from(node.id.as_str()),
            name: SharedString::from(node.name.as_str()),
            depth,
            selected: is_selected(&node.id),
            index: row_index,
            has_children,
            expanded,
            active: active_in_tree.get(&index).copied().unwrap_or(node.active),
            script_count: node.scripts.len() as i32,
            issue_count: issues.count,
            issue_tooltip: SharedString::from(issues.tooltip.as_str()),
            icon_token: SharedString::from(node_kind_icon_token(node)),
        });

        // Push children in reverse sorted order so they pop in ascending order;
        // a collapsed node contributes no rows for its subtree.
        if expanded {
            for child_index in children.into_iter().rev() {
                stack.push((child_index, depth + 1));
            }
        }
    }

    rows
}

fn active_in_tree_by_index(nodes: &[Node]) -> HashMap<usize, bool> {
    fn resolve(
        index: usize,
        nodes: &[Node],
        id_to_index: &HashMap<&str, usize>,
        memo: &mut HashMap<usize, bool>,
    ) -> bool {
        if let Some(value) = memo.get(&index) {
            return *value;
        }
        let node = &nodes[index];
        let active = node.active
            && node
                .parent_id
                .as_deref()
                .and_then(|parent_id| id_to_index.get(parent_id).copied())
                .map(|parent_index| resolve(parent_index, nodes, id_to_index, memo))
                .unwrap_or(true);
        memo.insert(index, active);
        active
    }

    let id_to_index = nodes
        .iter()
        .enumerate()
        .map(|(index, node)| (node.id.as_str(), index))
        .collect::<HashMap<_, _>>();
    let mut memo = HashMap::new();
    for index in 0..nodes.len() {
        resolve(index, nodes, &id_to_index, &mut memo);
    }
    memo
}

/// Full pre-order traversal of the world-node tree (ignoring collapse), used to
/// keep filtered results in a stable, tree-like order.
pub(super) fn preorder_indices(nodes: &[Node]) -> Vec<usize> {
    let mut out = Vec::with_capacity(nodes.len());
    let mut stack: Vec<usize> = root_indices_sorted(nodes).into_iter().rev().collect();
    while let Some(index) = stack.pop() {
        out.push(index);
        for child_index in child_indices_sorted(nodes, &nodes[index].id)
            .into_iter()
            .rev()
        {
            stack.push(child_index);
        }
    }
    out
}

pub(super) fn root_indices_sorted(nodes: &[Node]) -> Vec<usize> {
    let mut indices = nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node.parent_id.is_none())
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    indices.sort_by_key(|&index| (nodes[index].order, index));
    indices
}

pub(super) fn child_indices_sorted(nodes: &[Node], parent_id: &str) -> Vec<usize> {
    let mut indices = nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node.parent_id.as_deref() == Some(parent_id))
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    indices.sort_by_key(|&index| (nodes[index].order, index));
    indices
}
