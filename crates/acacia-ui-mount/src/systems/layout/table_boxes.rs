//! Marks the part each box plays in an HTML table on its layout node, so
//! table layout (CSS 2.1 §17) sizes the table from its columns and cells.
//! A table a collection backs keeps its own column projection and is left
//! unmarked with everything in it.

use crate::MountedUiInstance;
use acacia_ui_layout::{TableSpans, table_box};
use acacia_ui_style::Display;

pub(super) fn sync(state: &mut MountedUiInstance) {
    let mut changes = Vec::new();
    for live in state.live_nodes() {
        let Some(taffy) = live.state().taffy_node else {
            continue;
        };
        let index = live.index();
        let display = live.style().display;
        let part = if live.node().is_element() && is_table_part(display) && !in_collection_table(state, index) {
            table_box(live.style(), spans(state, index, display))
        } else {
            None
        };
        if state.layout_tree.table_box(taffy) != part {
            changes.push((taffy, part));
        }
    }
    for (taffy, part) in changes {
        state.layout_tree.set_table_box(taffy, part);
    }
    super::anonymous_tables::sync(state);
}

/// Repaint every cell of the table the part at `index` is in, when the
/// part's border colours or styles change in the collapsing border model:
/// a cell paints the grid line segments along its edges, whichever box's
/// border won each of them (CSS 2.1 §17.6.2).
pub(in crate::systems) fn repaint_collapsed_cells(
    state: &mut MountedUiInstance,
    index: u32,
    old: &acacia_ui_style::ComputedStyle,
) {
    let style = state.style(index);
    let collapsed =
        |style: &acacia_ui_style::ComputedStyle| style.border_collapse == acacia_ui_style::BorderCollapse::Collapse;
    if !is_table_part(style.display)
        || !(collapsed(style) || collapsed(old))
        || (style.border_color == old.border_color && style.border_style == old.border_style)
    {
        return;
    }
    // The table the part is in, or for parts in an anonymous table the
    // element that holds it.
    let view = state.view();
    let mut table = index;
    while !matches!(view.style(table).display, Display::Table | Display::InlineTable)
        && is_table_part(view.style(table).display)
        && let Some(parent) = view.parent(table)
    {
        table = parent;
    }
    let mut cells = Vec::new();
    let mut pending = vec![table];
    while let Some(node) = pending.pop() {
        for &child in view.children(node) {
            if view.node(child).is_element() {
                if view.style(child).display == Display::TableCell {
                    cells.push(child);
                }
                pending.push(child);
            }
        }
    }
    for cell in cells {
        if let Some(mut live) = state.live_node_mut(cell) {
            live.mark_local(acacia_ui_layout::DirtyFlags::PAINT_DIRTY);
        }
    }
}

fn is_table_part(display: Display) -> bool {
    matches!(
        display,
        Display::Table
            | Display::InlineTable
            | Display::TableCaption
            | Display::TableHeaderGroup
            | Display::TableRowGroup
            | Display::TableFooterGroup
            | Display::TableRow
            | Display::TableCell
            | Display::TableColumnGroup
            | Display::TableColumn
    )
}

/// Whether the nearest table at or above `index` is one a collection backs.
fn in_collection_table(state: &MountedUiInstance, index: u32) -> bool {
    let view = state.view();
    let mut cursor = Some(index);
    while let Some(node) = cursor {
        if matches!(state.style(node).display, Display::Table | Display::InlineTable) {
            return state.tables.iter().any(|table| table.view == node);
        }
        cursor = view.parent(node);
    }
    false
}

/// `colspan` and `rowspan` on a cell (HTML §4.9.11), `span` on a column or
/// column group (HTML §4.9.3, §4.9.4), with the limits and fallbacks the
/// HTML table model gives them.
fn spans(state: &MountedUiInstance, index: u32, display: Display) -> TableSpans {
    let number = |name: &str| {
        state
            .view()
            .value(index, name)
            .and_then(|value| value.trim().parse::<u32>().ok())
    };
    match display {
        Display::TableCell => TableSpans {
            columns: number("colspan").filter(|&span| span >= 1).unwrap_or(1).min(1000),
            rows: number("rowspan").unwrap_or(1).min(65534),
        },
        Display::TableColumn | Display::TableColumnGroup => TableSpans {
            columns: number("span").filter(|&span| span >= 1).unwrap_or(1).min(1000),
            rows: 1,
        },
        _ => TableSpans::default(),
    }
}

/// Put the backgrounds of a table's parts in the layers CSS 2.1 §17.5.1
/// paints them in: column groups, then columns, row groups, rows and last
/// the cells, each cell with what is inside it. Within a layer the parts
/// keep their tree order, so a cell spanning rows paints over every row it
/// spans.
pub(in crate::systems) fn order_table_layers(
    tree: crate::mounted::MountedDom<'_>,
    table: u32,
    blocks: &mut [crate::systems::geometry::stacking::BlockEntry],
) {
    use crate::systems::geometry::stacking::BlockEntry;

    let layer = |entry: &BlockEntry| {
        let node = match entry {
            BlockEntry::Element(placement) => placement.idx,
            BlockEntry::Generated(placed) => placed.owner,
        };
        // A cell and everything inside it are in the top layer.
        let mut inside = Some(node);
        while let Some(part) = inside
            && part != table
        {
            if tree.style(part).display == Display::TableCell {
                return 4;
            }
            inside = tree.parent(part);
        }
        match tree.style(node).display {
            Display::TableColumnGroup => 0,
            Display::TableColumn => 1,
            Display::TableHeaderGroup | Display::TableRowGroup | Display::TableFooterGroup => 2,
            Display::TableRow => 3,
            _ => 4,
        }
    };
    blocks.sort_by_key(layer);
}
