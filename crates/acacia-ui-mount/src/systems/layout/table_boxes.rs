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
