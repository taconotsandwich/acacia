use std::collections::HashSet;

use acacia_core::Entity;
use acacia_ui_layout::{TableCellSlot, TableRole};
use acacia_window::WindowAccessibilityTableInfo;

use super::UISemanticRole;
use crate::MountedUIInstance;
use crate::ecs_dom::UITreeView;

pub fn role(view: UITreeView<'_, '_>, state: &MountedUIInstance, node: Entity) -> Option<UISemanticRole> {
    let tag = view.tag(node);
    if state.tables.iter().any(|table| table.view == node) {
        return Some(UISemanticRole::Table);
    }
    if state.tables.iter().any(|table| table.header == node) {
        return Some(UISemanticRole::Row);
    }
    if state
        .table_column(view.world, node)
        .is_some_and(|(table, column)| state.tables[table].columns[column].header == node)
    {
        return Some(UISemanticRole::ColumnHeader);
    }
    if let Some((view_idx, _)) = state.projected_item(node)
        && state
            .tables
            .iter()
            .any(|table| table.view == state.collection_views[view_idx].element)
    {
        return match tag {
            "tr" => Some(UISemanticRole::Row),
            "td" => Some(UISemanticRole::Cell),
            _ => None,
        };
    }
    match tag {
        "table" => return Some(UISemanticRole::Table),
        "tr" if has_static_table_ancestor(view, state, node) => return Some(UISemanticRole::Row),
        "th" if has_static_table_ancestor(view, state, node) => return Some(header_role(view, state, node)),
        "td" if has_static_table_ancestor(view, state, node) => return Some(UISemanticRole::Cell),
        _ => {}
    }
    None
}

fn header_role(view: UITreeView<'_, '_>, state: &MountedUIInstance, node: Entity) -> UISemanticRole {
    let scope = view.value(node, "scope").unwrap_or_default();
    let scope_is = |keywords: [&str; 2]| keywords.iter().any(|keyword| scope.eq_ignore_ascii_case(keyword));
    if scope_is(["row", "rowgroup"]) {
        return UISemanticRole::RowHeader;
    }
    if scope_is(["col", "colgroup"]) {
        return UISemanticRole::ColumnHeader;
    }
    let tree = &state.layout_tree;
    let placed = view.taffy_node(node).and_then(|taffy| {
        let geometry = tree.table_geometry(tree.enclosing_table(taffy)?)?;
        let header = geometry.cells.iter().find(|slot| slot.node == taffy)?;
        Some((geometry, header))
    });
    let Some((geometry, header)) = placed else {
        return UISemanticRole::ColumnHeader;
    };
    let data = data_cells(view, node);
    let data_covers = |covers: fn(&TableCellSlot, &TableCellSlot) -> bool| {
        geometry
            .cells
            .iter()
            .any(|slot| data.contains(&slot.node) && covers(slot, header))
    };
    if !data_covers(|slot, header| overlap(slot.row, slot.rows, header.row, header.rows)) {
        UISemanticRole::ColumnHeader
    } else if !data_covers(|slot, header| overlap(slot.column, slot.columns, header.column, header.columns)) {
        UISemanticRole::RowHeader
    } else {
        UISemanticRole::Cell
    }
}

fn overlap(start: u32, length: u32, other: u32, other_length: u32) -> bool {
    start < other + other_length && other < start + length
}

fn data_cells(view: UITreeView<'_, '_>, node: Entity) -> HashSet<taffy::NodeId> {
    let table = std::iter::successors(view.parent(node), |&parent| view.parent(parent))
        .find(|&ancestor| view.tag(ancestor) == "table");
    let mut pending: Vec<Entity> = table.map(|table| view.children(table).to_vec()).unwrap_or_default();
    let mut cells = HashSet::new();
    while let Some(next) = pending.pop() {
        match view.tag(next) {
            "table" => {}
            "td" => cells.extend(view.taffy_node(next)),
            _ => pending.extend_from_slice(view.children(next)),
        }
    }
    cells
}

fn has_static_table_ancestor(view: UITreeView<'_, '_>, state: &MountedUIInstance, mut node: Entity) -> bool {
    while let Some(parent) = view.parent(node) {
        if view.tag(parent) == "table" {
            return !state.tables.iter().any(|table| table.view == parent);
        }
        node = parent;
    }
    false
}

pub fn info(view: UITreeView<'_, '_>, state: &MountedUIInstance, node: Entity) -> Option<WindowAccessibilityTableInfo> {
    for table in &state.tables {
        let Some(view_idx) = state
            .collection_views
            .iter()
            .position(|view| view.element == table.view)
        else {
            continue;
        };
        let Some(projection) = state.collections.projection(view_idx) else {
            continue;
        };
        if node == table.view {
            return Some(WindowAccessibilityTableInfo {
                row_count: Some(
                    state
                        .collection_records(state.collection_views[view_idx].collection)?
                        .len() as u32
                        + 1,
                ),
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
            let root = item.root;
            let column = table
                .columns
                .iter()
                .position(|column| item.nodes.get(column.cell as usize) == Some(&node));
            if node == root || column.is_some() {
                return Some(WindowAccessibilityTableInfo {
                    row_index: Some(logical as u32 + 1),
                    column_index: column.map(|column| column as u32),
                    ..Default::default()
                });
            }
        }
    }
    static_info(view, state, node)
}

fn static_info(
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    node: Entity,
) -> Option<WindowAccessibilityTableInfo> {
    let tree = &state.layout_tree;
    let taffy = view.taffy_node(node)?;
    match tree.table_box(taffy)?.role {
        TableRole::Table(_) => {
            let geometry = tree.table_geometry(taffy)?;
            Some(WindowAccessibilityTableInfo {
                row_count: Some(geometry.rows.len() as u32),
                column_count: Some(geometry.columns.len() as u32),
                ..Default::default()
            })
        }
        TableRole::Row => {
            let geometry = tree.table_geometry(tree.enclosing_table(taffy)?)?;
            let row = geometry.row_nodes.iter().position(|row| *row == Some(taffy))?;
            Some(WindowAccessibilityTableInfo {
                row_index: Some(row as u32),
                ..Default::default()
            })
        }
        TableRole::Cell(_) => {
            let geometry = tree.table_geometry(tree.enclosing_table(taffy)?)?;
            let slot = geometry.cells.iter().find(|slot| slot.node == taffy)?;
            Some(WindowAccessibilityTableInfo {
                row_index: Some(slot.row),
                column_index: Some(slot.column),
                row_span: Some(slot.rows),
                column_span: Some(slot.columns),
                ..Default::default()
            })
        }
        _ => None,
    }
}
