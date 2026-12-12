use std::collections::HashSet;

use super::UiSemanticRole;
use crate::MountedUiInstance;
use acacia_ui_layout::{TableCellSlot, TableRole};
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
        "th" if has_static_table_ancestor(state, node) => return Some(header_role(state, node)),
        "td" if has_static_table_ancestor(state, node) => return Some(UiSemanticRole::Cell),
        _ => {}
    }
    None
}

/// The role HTML-AAM gives a static table's `th`. Its `scope` (HTML §4.9.10)
/// names a row or row group header, or a column or column group header,
/// outright. A missing or unknown keyword is the automatic state, where the
/// HTML table model's header rule decides (HTML §4.9.12): a column header
/// when no data cell covers its rows, else a row header when none covers its
/// columns, else a cell. Before the table is laid out its grid is unknown,
/// and such a header is a column header.
fn header_role(state: &MountedUiInstance, node: u32) -> UiSemanticRole {
    let scope = state.view().value(node, "scope").unwrap_or_default();
    let scope_is = |keywords: [&str; 2]| keywords.iter().any(|keyword| scope.eq_ignore_ascii_case(keyword));
    if scope_is(["row", "rowgroup"]) {
        return UiSemanticRole::RowHeader;
    }
    if scope_is(["col", "colgroup"]) {
        return UiSemanticRole::ColumnHeader;
    }
    let tree = &state.layout_tree;
    let placed = state
        .view()
        .live_node(node)
        .and_then(|live| live.state().taffy_node)
        .and_then(|taffy| {
            let geometry = tree.table_geometry(tree.enclosing_table(taffy)?)?;
            let header = geometry.cells.iter().find(|slot| slot.node == taffy)?;
            Some((geometry, header))
        });
    let Some((geometry, header)) = placed else {
        return UiSemanticRole::ColumnHeader;
    };
    let data = data_cells(state, node);
    let data_covers = |covers: fn(&TableCellSlot, &TableCellSlot) -> bool| {
        geometry
            .cells
            .iter()
            .any(|slot| data.contains(&slot.node) && covers(slot, header))
    };
    if !data_covers(|slot, header| overlap(slot.row, slot.rows, header.row, header.rows)) {
        UiSemanticRole::ColumnHeader
    } else if !data_covers(|slot, header| overlap(slot.column, slot.columns, header.column, header.columns)) {
        UiSemanticRole::RowHeader
    } else {
        UiSemanticRole::Cell
    }
}

fn overlap(start: u32, length: u32, other: u32, other_length: u32) -> bool {
    start < other + other_length && other < start + length
}

/// The layout nodes of the data cells (`td`) in the table `node` sits in,
/// leaving out the tables nested in it.
fn data_cells(state: &MountedUiInstance, node: u32) -> HashSet<taffy::NodeId> {
    let view = state.view();
    let table = std::iter::successors(view.parent(node), |&parent| view.parent(parent))
        .find(|&ancestor| view.node(ancestor).tag == "table");
    let mut pending: Vec<u32> = table.map(|table| view.children(table).to_vec()).unwrap_or_default();
    let mut cells = HashSet::new();
    while let Some(next) = pending.pop() {
        match view.node(next).tag.as_str() {
            "table" => {}
            "td" => cells.extend(view.live_node(next).and_then(|live| live.state().taffy_node)),
            _ => pending.extend_from_slice(view.children(next)),
        }
    }
    cells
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
        let Some(view) = state
            .collection_views
            .iter()
            .position(|view| view.element == table.view)
        else {
            continue;
        };
        let Some(projection) = state.collections.projection(view) else {
            continue;
        };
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
            let root = item.root;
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
    static_info(state, node)
}

/// What a laid-out HTML table, row or cell tells assistive technology: the
/// table's grid size, a row's index, a cell's slot and spans.
fn static_info(state: &MountedUiInstance, node: u32) -> Option<WindowAccessibilityTableInfo> {
    let tree = &state.layout_tree;
    let taffy = state.view().live_node(node)?.state().taffy_node?;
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
