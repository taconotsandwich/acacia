use std::collections::HashSet;

use acacia_editor::presentation::hierarchy::{flatten_hierarchy, hierarchy_issue_summaries};
use acacia_editor::state::EditorPanelSnapshot;
use slint::{Model, ModelRc};

use super::{vec_model, PanelSurfaces};
use crate::HierarchyRow;

pub(super) fn set_world_hierarchy(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let panel = surfaces.world_hierarchy();
    let view = &snapshot.presentation.hierarchy;
    panel.set_world_hierarchy_filter(view.filter.as_str().into());
    panel.set_world_hierarchy_collapsed(vec_model(
        view.collapsed.iter().map(|id| id.as_str().into()).collect(),
    ));
    panel.set_world_hierarchy_anchor_id(view.anchor.as_str().into());
    let selected_ids: HashSet<String> = snapshot.selected_node_ids.iter().cloned().collect();
    let issue_summaries = hierarchy_issue_summaries(&snapshot.diagnostics);
    let rows = flatten_hierarchy(
        &snapshot.nodes,
        &snapshot.selected_node_id,
        &view.collapsed,
        &selected_ids,
        &view.filter,
        &issue_summaries,
    );
    panel.set_world_hierarchy_rows(vec_model(rows.into_iter().map(Into::into).collect()));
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

impl From<acacia_editor::presentation::hierarchy::HierarchyRow> for HierarchyRow {
    fn from(row: acacia_editor::presentation::hierarchy::HierarchyRow) -> Self {
        Self {
            id: row.id.into(),
            name: row.name.into(),
            depth: row.depth,
            selected: row.selected,
            index: row.index,
            has_children: row.has_children,
            expanded: row.expanded,
            active: row.active,
            script_count: row.script_count,
            issue_count: row.issue_count,
            issue_tooltip: row.issue_tooltip.into(),
            icon_token: row.icon_token.into(),
        }
    }
}
