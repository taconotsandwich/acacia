//! The grid a table's box tree forms: captions, columns, row groups in
//! display order, rows, and the slots every cell takes (CSS 2.1 §17.2.1,
//! HTML §4.9.12).

use super::LayoutTree;
use crate::table::{CellAlign, RowGroupKind, TableRole};
use acacia_ui_style::CaptionSide;
use std::ops::Range;
use taffy::{Dimension, NodeId};

#[derive(Default)]
pub(super) struct Grid {
    pub(super) captions: Vec<(NodeId, CaptionSide)>,
    pub(super) columns: Vec<Column>,
    pub(super) column_boxes: Vec<ColumnBox>,
    pub(super) groups: Vec<Group>,
    pub(super) rows: Vec<Row>,
    pub(super) cells: Vec<Cell>,
    /// Boxes inside the table that make no table box: hidden ones and the
    /// children of columns.
    pub(super) hidden: Vec<NodeId>,
    pub(super) out_of_flow: Vec<NodeId>,
}

pub(super) struct Column {
    pub(super) width: Dimension,
    pub(super) collapse: bool,
}

/// A column or column group box over `span` columns from `start`.
pub(super) struct ColumnBox {
    pub(super) node: NodeId,
    pub(super) parent: NodeId,
    pub(super) start: usize,
    pub(super) span: usize,
    pub(super) is_group: bool,
}

/// A row group; `node` is `None` for the anonymous group around rows
/// placed straight in the table.
pub(super) struct Group {
    pub(super) node: Option<NodeId>,
    pub(super) rows: Range<usize>,
}

/// A row; `node` is `None` for the anonymous row around cells placed
/// straight in a table or row group.
pub(super) struct Row {
    pub(super) node: Option<NodeId>,
    pub(super) parent: NodeId,
    pub(super) group: usize,
    pub(super) collapse: bool,
}

pub(super) struct Cell {
    pub(super) node: NodeId,
    /// The layout parent the cell's position is relative to.
    pub(super) parent: NodeId,
    pub(super) row: usize,
    pub(super) column: usize,
    pub(super) rows: usize,
    pub(super) columns: usize,
    pub(super) align: CellAlign,
    /// A box that is no cell, standing in an anonymous cell.
    pub(super) anonymous: bool,
}

enum Item {
    Role(TableRole),
    Hidden,
    OutOfFlow,
    Other,
}

fn item(tree: &LayoutTree, node: NodeId) -> Item {
    let entry = tree.node(node);
    if let Some(slot) = entry.table.as_deref() {
        return Item::Role(slot.part.role);
    }
    if entry.style.display == taffy::Display::None {
        Item::Hidden
    } else if entry.style.position.is_out_of_flow() {
        Item::OutOfFlow
    } else {
        Item::Other
    }
}

fn collapses(tree: &LayoutTree, node: NodeId) -> bool {
    tree.node(node).table.as_deref().is_some_and(|slot| slot.part.collapse)
}

/// The grid of `table`: the first header group leads and the first footer
/// group trails the others, which keep source order.
pub(super) fn build_grid(tree: &LayoutTree, table: NodeId) -> Grid {
    let mut grid = Grid::default();
    let mut sources: Vec<(Option<NodeId>, RowGroupKind, Vec<NodeId>)> = Vec::new();
    let mut loose = Vec::new();
    for &child in &tree.node(table).children {
        match item(tree, child) {
            Item::Role(TableRole::Caption(side)) => grid.captions.push((child, side)),
            Item::Role(TableRole::ColumnGroup { span }) => add_column_group(tree, &mut grid, table, child, span),
            Item::Role(TableRole::Column { span }) => add_columns(tree, &mut grid, table, child, span, false),
            Item::Role(TableRole::RowGroup(kind)) => {
                if !loose.is_empty() {
                    sources.push((None, RowGroupKind::Body, std::mem::take(&mut loose)));
                }
                sources.push((Some(child), kind, tree.node(child).children.clone()));
            }
            Item::Hidden => grid.hidden.push(child),
            Item::OutOfFlow => grid.out_of_flow.push(child),
            Item::Role(_) | Item::Other => loose.push(child),
        }
    }
    if !loose.is_empty() {
        sources.push((None, RowGroupKind::Body, loose));
    }
    let header = sources.iter().position(|source| source.1 == RowGroupKind::Header);
    let footer = sources.iter().position(|source| source.1 == RowGroupKind::Footer);
    let middle = (0..sources.len()).filter(|&index| Some(index) != header && Some(index) != footer);
    for index in header.into_iter().chain(middle).chain(footer) {
        let (node, _, items) = &sources[index];
        add_group(tree, &mut grid, table, *node, items);
    }
    let extent = grid
        .cells
        .iter()
        .map(|cell| cell.column + cell.columns)
        .max()
        .unwrap_or(0);
    while grid.columns.len() < extent {
        grid.columns.push(Column {
            width: Dimension::auto(),
            collapse: false,
        });
    }
    grid
}

fn add_column_group(tree: &LayoutTree, grid: &mut Grid, table: NodeId, group: NodeId, span: u32) {
    let start = grid.columns.len();
    let collapse = collapses(tree, group);
    let mut has_columns = false;
    for &child in &tree.node(group).children {
        match item(tree, child) {
            Item::Role(TableRole::Column { span }) => {
                has_columns = true;
                add_columns(tree, grid, group, child, span, collapse);
            }
            _ => grid.hidden.push(child),
        }
    }
    if !has_columns {
        let width = tree.node(group).style.size.width;
        for _ in 0..span.max(1) {
            grid.columns.push(Column { width, collapse });
        }
    }
    grid.column_boxes.push(ColumnBox {
        node: group,
        parent: table,
        start,
        span: grid.columns.len() - start,
        is_group: true,
    });
}

fn add_columns(tree: &LayoutTree, grid: &mut Grid, parent: NodeId, column: NodeId, span: u32, collapse: bool) {
    let start = grid.columns.len();
    let width = tree.node(column).style.size.width;
    let collapse = collapse || collapses(tree, column);
    for _ in 0..span.max(1) {
        grid.columns.push(Column { width, collapse });
    }
    grid.hidden.extend(tree.node(column).children.iter().copied());
    grid.column_boxes.push(ColumnBox {
        node: column,
        parent,
        start,
        span: span.max(1) as usize,
        is_group: false,
    });
}

/// Adds a row group and gives each of its cells the first free slot of its
/// row, past the slots cells from rows above still span; `rowspan` 0 and
/// spans past the group's last row end at that row.
fn add_group(tree: &LayoutTree, grid: &mut Grid, table: NodeId, node: Option<NodeId>, items: &[NodeId]) {
    let group = grid.groups.len();
    let start = grid.rows.len();
    let parent = node.unwrap_or(table);
    let group_collapse = node.is_some_and(|node| collapses(tree, node));
    let mut rows: Vec<(Option<NodeId>, NodeId, Vec<NodeId>)> = Vec::new();
    let mut loose = Vec::new();
    for &child in items {
        match item(tree, child) {
            Item::Role(TableRole::Row) => {
                if !loose.is_empty() {
                    rows.push((None, parent, std::mem::take(&mut loose)));
                }
                rows.push((Some(child), child, tree.node(child).children.clone()));
            }
            Item::Hidden | Item::Role(TableRole::Column { .. } | TableRole::ColumnGroup { .. }) => {
                grid.hidden.push(child);
            }
            Item::OutOfFlow => grid.out_of_flow.push(child),
            _ => loose.push(child),
        }
    }
    if !loose.is_empty() {
        rows.push((None, parent, loose));
    }
    let end = start + rows.len();
    let mut taken_until: Vec<usize> = Vec::new();
    for (offset, (row_node, cell_parent, cells)) in rows.into_iter().enumerate() {
        let row = start + offset;
        grid.rows.push(Row {
            node: row_node,
            parent,
            group,
            collapse: group_collapse || row_node.is_some_and(|node| collapses(tree, node)),
        });
        let mut column = 0;
        for cell in cells {
            let (columns, rows, align, anonymous) = match item(tree, cell) {
                Item::Hidden | Item::Role(TableRole::Column { .. } | TableRole::ColumnGroup { .. }) => {
                    grid.hidden.push(cell);
                    continue;
                }
                Item::OutOfFlow => {
                    grid.out_of_flow.push(cell);
                    continue;
                }
                Item::Role(TableRole::Cell(spec)) => {
                    (spec.columns.max(1) as usize, spec.rows as usize, spec.align, false)
                }
                _ => (1, 1, CellAlign::Top, true),
            };
            while taken_until.get(column).is_some_and(|&until| until > row) {
                column += 1;
            }
            let rows = if rows == 0 { end - row } else { rows.min(end - row) };
            if taken_until.len() < column + columns {
                taken_until.resize(column + columns, 0);
            }
            for until in &mut taken_until[column..column + columns] {
                *until = row + rows;
            }
            grid.cells.push(Cell {
                node: cell,
                parent: cell_parent,
                row,
                column,
                rows,
                columns,
                align,
                anonymous,
            });
            column += columns;
        }
    }
    grid.groups.push(Group { node, rows: start..end });
}
