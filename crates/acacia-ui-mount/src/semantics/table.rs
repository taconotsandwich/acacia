use super::UiSemanticRole;
use crate::MountedUiInstance;
use acacia_window::WindowAccessibilityTableInfo;

pub fn role(state: &MountedUiInstance, node: u32) -> Option<UiSemanticRole> {
    let tag = state.view().node(node).tag.as_str();
    if state.tables.iter().any(|table| table.view == node) {
        return Some(UiSemanticRole::Table);
    }
    if state.tables.iter().any(|table| table.header == node) {
        return Some(UiSemanticRole::Row);
    }
    if state
        .table_column(node)
        .is_some_and(|(table, column)| state.tables[table].columns[column].header == node)
    {
        return Some(UiSemanticRole::ColumnHeader);
    }
    if let Some((view, _)) = state.projected_item(node)
        && state
            .tables
            .iter()
            .any(|table| table.view == state.collection_views[view].element)
    {
        return match tag {
            "tr" => Some(UiSemanticRole::Row),
            "td" => Some(UiSemanticRole::Cell),
            _ => None,
        };
    }
    match tag {
        "table" => return Some(UiSemanticRole::Table),
        "tr" if has_static_table_ancestor(state, node) => return Some(UiSemanticRole::Row),
        "th" if has_static_table_ancestor(state, node) => return Some(UiSemanticRole::ColumnHeader),
        "td" if has_static_table_ancestor(state, node) => return Some(UiSemanticRole::Cell),
        _ => {}
    }
    None
}

fn has_static_table_ancestor(state: &MountedUiInstance, mut node: u32) -> bool {
    while let Some(parent) = state.view().parent(node) {
        if state.view().node(parent).tag == "table" {
            return !state.tables.iter().any(|table| table.view == parent);
        }
        node = parent;
    }
    false
}

pub fn info(state: &MountedUiInstance, node: u32) -> Option<WindowAccessibilityTableInfo> {
    for table in &state.tables {
        let view = state
            .collection_views
            .iter()
            .position(|view| view.element == table.view)?;
        let projection = state.collections.projection(view)?;
        if node == table.view {
            return Some(WindowAccessibilityTableInfo {
                row_count: Some(state.collection_records(state.collection_views[view].collection)?.len() as u32 + 1),
                column_count: Some(table.columns.len() as u32),
                ..Default::default()
            });
        }
        if node == table.header {
            return Some(WindowAccessibilityTableInfo {
                row_index: Some(0),
                ..Default::default()
            });
        }
        if let Some(column) = table.columns.iter().position(|column| column.header == node) {
            let field = table.columns[column].field;
            return Some(WindowAccessibilityTableInfo {
                row_index: Some(0),
                column_index: Some(column as u32),
                sort_ascending: projection
                    .sort
                    .filter(|(known, _)| *known == field)
                    .map(|(_, ascending)| ascending),
                ..Default::default()
            });
        }
        for ((_, item), &logical) in projection.mounted.iter().zip(&projection.rows.indices) {
            let root = projection.items[*item].root;
            let column = table.columns.iter().position(|column| root + column.cell == node);
            if node == root || column.is_some() {
                return Some(WindowAccessibilityTableInfo {
                    row_index: Some(logical as u32 + 1),
                    column_index: column.map(|column| column as u32),
                    ..Default::default()
                });
            }
        }
    }
    None
}
