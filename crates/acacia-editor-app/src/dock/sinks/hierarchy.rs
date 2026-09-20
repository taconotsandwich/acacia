use acacia_editor::presentation::hierarchy::{reparent_mark, world_hierarchy_rows};
use acacia_editor::state::EditorPanelSnapshot;

use super::{vec_model, PanelSurfaces};
use crate::HierarchyRow;

pub(super) fn set_world_hierarchy(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let panel = surfaces.world_hierarchy();
    panel.set_document_stamp(
        format!(
            "{}\n{}",
            snapshot.project_path,
            snapshot.world_document_path.as_deref().unwrap_or_default()
        )
        .into(),
    );
    let view = &snapshot.presentation.hierarchy;
    let rename = acacia_editor::presentation::rename::RenameSession::world(snapshot);
    surfaces
        .bridge()
        .set_renaming_node_id(rename.map_or("", |edit| edit.target.as_str()).into());
    panel.set_world_hierarchy_filter(view.filter.as_str().into());
    panel.set_world_hierarchy_collapsed(vec_model(
        view.collapsed.iter().map(|id| id.as_str().into()).collect(),
    ));
    panel.set_world_hierarchy_anchor_id(view.anchor.as_str().into());
    let (marked_id, status) = reparent_mark(snapshot);
    surfaces
        .bridge()
        .set_reparent_marked_node_id(marked_id.into());
    surfaces.bridge().set_reparent_mark_status(status.into());
    let rows = world_hierarchy_rows(snapshot);
    panel.set_world_hierarchy_rows(vec_model(rows.into_iter().map(Into::into).collect()));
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
