use crate::state::{EditorDiagnostic, EditorPanelSnapshot, Node, NodeDimension};
use acacia_api_desc::{ComponentDescriptor, EditorIcons, RoleScope};
use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};

/// The roles the Hierarchy can be viewed as, in the order its switch lists
/// them.
pub const VIEWED_ROLES: [RoleScope; 3] = [RoleScope::Any, RoleScope::Server, RoleScope::Client];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HierarchyRow {
    pub id: String,
    pub name: String,
    pub depth: i32,
    pub selected: bool,
    pub index: i32,
    pub has_children: bool,
    pub expanded: bool,
    pub active: bool,
    pub script_count: i32,
    pub issue_count: i32,
    pub issue_tooltip: String,
    pub icon_token: String,
    /// Why the role the Hierarchy is viewed as does not load the node.
    pub outside_role: Option<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HierarchyIssueSummary {
    messages: Vec<String>,
}

impl HierarchyIssueSummary {
    fn count(&self) -> i32 {
        self.messages.len() as i32
    }

    fn tooltip(&self) -> String {
        match self.messages.as_slice() {
            [] => String::new(),
            [one] => one.clone(),
            [first, others @ ..] => format!("{first} (+{} more)", others.len()),
        }
    }
}

pub fn hierarchy_issue_summaries(diagnostics: &[EditorDiagnostic]) -> HashMap<String, HierarchyIssueSummary> {
    let mut grouped: HashMap<String, HierarchyIssueSummary> = HashMap::new();
    for diagnostic in diagnostics {
        if let Some(node_id) = diagnostic.node_id() {
            let summary = grouped.entry(node_id.to_string()).or_default();
            summary.messages.push(diagnostic_tooltip(diagnostic));
        }
    }
    grouped
}

fn diagnostic_tooltip(diagnostic: &EditorDiagnostic) -> String {
    match &diagnostic.remedy {
        Some(remedy) if !remedy.is_empty() => format!("{} {}", diagnostic.message, remedy),
        _ => diagnostic.message.clone(),
    }
}

/// The node kind's icon when no visible authoring component declares one.
pub fn node_kind_icon_token(node: &Node) -> &'static str {
    match node.dimension() {
        NodeDimension::General => EditorIcons::DOCUMENT,
        NodeDimension::D2 => EditorIcons::SQUARES_2X2,
        NodeDimension::D3 => EditorIcons::CUBE,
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
pub fn flatten_hierarchy<N: Borrow<Node>>(
    nodes: &[N],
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
        let script_query = filter_lc.strip_prefix("s:").map(|query| query.trim().to_string());
        let mut rows = Vec::new();
        for index in preorder_indices(nodes) {
            let node: &Node = nodes[index].borrow();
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
                    id: String::from(node.id.as_str()),
                    name: String::from(node.name.as_str()),
                    depth: 0,
                    selected: is_selected(&node.id),
                    index: row_index,
                    has_children: false,
                    expanded: true,
                    active: active_in_tree.get(&index).copied().unwrap_or(node.active),
                    script_count: node.scripts.len() as i32,
                    issue_count: issues.count(),
                    issue_tooltip: issues.tooltip(),
                    icon_token: String::from(node_kind_icon_token(node)),
                    outside_role: None,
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
        let node: &Node = nodes[index].borrow();
        let children = child_indices_sorted(nodes, &node.id);
        let has_children = !children.is_empty();
        let expanded = !collapsed.contains(&node.id);
        let row_index = rows.len() as i32;
        let issues = issue_summaries.get(&node.id).cloned().unwrap_or_default();
        rows.push(HierarchyRow {
            id: String::from(node.id.as_str()),
            name: String::from(node.name.as_str()),
            depth,
            selected: is_selected(&node.id),
            index: row_index,
            has_children,
            expanded,
            active: active_in_tree.get(&index).copied().unwrap_or(node.active),
            script_count: node.scripts.len() as i32,
            issue_count: issues.count(),
            issue_tooltip: issues.tooltip(),
            icon_token: String::from(node_kind_icon_token(node)),
            outside_role: None,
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

fn active_in_tree_by_index<N: Borrow<Node>>(nodes: &[N]) -> HashMap<usize, bool> {
    fn resolve<N: Borrow<Node>>(
        index: usize,
        nodes: &[N],
        id_to_index: &HashMap<&str, usize>,
        memo: &mut HashMap<usize, bool>,
    ) -> bool {
        if let Some(value) = memo.get(&index) {
            return *value;
        }
        let node: &Node = nodes[index].borrow();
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
        .map(|(index, node)| (node.borrow().id.as_str(), index))
        .collect::<HashMap<_, _>>();
    let mut memo = HashMap::new();
    for index in 0..nodes.len() {
        resolve(index, nodes, &id_to_index, &mut memo);
    }
    memo
}

/// Full pre-order traversal of the world-node tree (ignoring collapse), used to
/// keep filtered results in a stable, tree-like order.
pub fn preorder_indices<N: Borrow<Node>>(nodes: &[N]) -> Vec<usize> {
    let mut out = Vec::with_capacity(nodes.len());
    let mut stack: Vec<usize> = root_indices_sorted(nodes).into_iter().rev().collect();
    while let Some(index) = stack.pop() {
        out.push(index);
        for child_index in child_indices_sorted(nodes, &nodes[index].borrow().id).into_iter().rev() {
            stack.push(child_index);
        }
    }
    out
}

pub fn root_indices_sorted<N: Borrow<Node>>(nodes: &[N]) -> Vec<usize> {
    let mut indices = nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| Borrow::<Node>::borrow(*node).parent_id.is_none())
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    indices.sort_by_key(|&index| (nodes[index].borrow().order, index));
    indices
}

pub fn child_indices_sorted<N: Borrow<Node>>(nodes: &[N], parent_id: &str) -> Vec<usize> {
    let mut indices = nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| Borrow::<Node>::borrow(*node).parent_id.as_deref() == Some(parent_id))
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    indices.sort_by_key(|&index| (nodes[index].borrow().order, index));
    indices
}

#[cfg(test)]
#[path = "../tests/presentation/hierarchy.rs"]
mod tests;

fn visible_authoring(descriptor: &ComponentDescriptor) -> bool {
    let classification = &descriptor.classification;
    classification.authoring && !classification.hidden && !classification.runtime_only
}

fn has_descriptor(components: &acacia_binary::Table, descriptor: &ComponentDescriptor) -> bool {
    components.contains_key(&descriptor.name)
        || components.contains_key(descriptor.key.as_str())
        || components.contains_key(&descriptor.id.to_string())
}

fn node_icon<'a>(node: &Node, snapshot: &'a EditorPanelSnapshot) -> &'a str {
    if let Some(descriptor) = snapshot
        .component_descriptors
        .iter()
        .find(|descriptor| visible_authoring(descriptor) && has_descriptor(&node.components, descriptor))
    {
        return descriptor.icon.as_deref().unwrap_or_else(|| node_kind_icon_token(node));
    }
    if let Some(behavior) = snapshot.script_behaviors.iter().find(|behavior| {
        visible_authoring(&behavior.descriptor)
            && (node.scripts.keys().any(|name| behavior.is_named(name))
                || node.scripts.contains_key(&behavior.simple_name)
                || has_descriptor(&node.scripts, &behavior.descriptor))
    }) {
        return behavior.descriptor.icon.as_deref().unwrap_or(EditorIcons::SCRIPT);
    }
    node_kind_icon_token(node)
}

/// The World Hierarchy's rows: the running world while Play runs, and the
/// authored one otherwise. While that one is viewed as one role, its rows say
/// what the role does not load, and what is wrong with a node's own role comes
/// first among the node's issues.
pub fn world_hierarchy_rows(snapshot: &EditorPanelSnapshot) -> Vec<HierarchyRow> {
    let view = &snapshot.presentation.hierarchy;
    let nodes = snapshot.play_nodes.as_deref().unwrap_or(&snapshot.nodes);
    let outside = snapshot.outside_role.as_deref();
    let mut issues = hierarchy_issue_summaries(&snapshot.diagnostics);
    for (node, message) in outside.into_iter().flat_map(|outside| outside.issues()) {
        issues
            .entry(node.clone())
            .or_default()
            .messages
            .insert(0, message.clone());
    }
    let mut rows = flatten_hierarchy(
        nodes,
        &snapshot.selected_node_id,
        &view.collapsed,
        &snapshot.selected_node_ids.iter().cloned().collect(),
        &view.filter,
        &issues,
    );
    for row in &mut rows {
        row.outside_role = outside.and_then(|outside| outside.node(&row.id)).map(str::to_owned);
        if let Some(node) = nodes.iter().find(|node| node.id == row.id) {
            row.icon_token = node_icon(node, snapshot).into();
        }
    }
    rows
}

pub fn reparent_mark(snapshot: &crate::state::EditorPanelSnapshot) -> (&str, String) {
    snapshot
        .nodes
        .iter()
        .find(|node| node.id == snapshot.presentation.reparent_marked_node)
        .map(|node| (node.id.as_str(), super::selection::reparent_mark_status(&node.name)))
        .unwrap_or_default()
}
