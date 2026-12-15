//! Anonymous table boxes (CSS 2.1 §17.2.1): each run of consecutive table
//! parts whose parent is no table box is wrapped in an anonymous table,
//! which lays the run out as a table and paints nothing of its own. Table
//! layout then supplies the anonymous rows and cells the run is missing.

use crate::MountedUIInstance;
use acacia_core::Rect;
use acacia_ui_layout::{TableBox, TableFormat, TableRole};
use acacia_ui_style::{BorderStyle, Display, TableLayout};
use std::collections::HashMap;

/// The anonymous tables a document's layout tree holds.
#[derive(Default)]
pub struct AnonymousTables {
    tables: Vec<AnonymousTable>,
}

struct AnonymousTable {
    /// The element whose children the run is.
    parent: u32,
    /// The run's first part, which names the table across rebuilds.
    first: u32,
    node: taffy::NodeId,
    /// The parts the table wraps.
    parts: Vec<u32>,
}

/// Whether a box of `display` belongs inside a table box.
fn is_table_part(display: Display) -> bool {
    matches!(
        display,
        Display::TableCaption
            | Display::TableHeaderGroup
            | Display::TableRowGroup
            | Display::TableFooterGroup
            | Display::TableRow
            | Display::TableCell
            | Display::TableColumnGroup
            | Display::TableColumn
    )
}

/// Whether table layout already places the table parts among the children
/// of a box of `display`.
fn holds_table_parts(display: Display) -> bool {
    matches!(
        display,
        Display::Table
            | Display::InlineTable
            | Display::TableHeaderGroup
            | Display::TableRowGroup
            | Display::TableFooterGroup
            | Display::TableRow
            | Display::TableColumnGroup
    )
}

/// The anonymous table around parts of `parent`: it inherits the table
/// longhands that inherit and takes the initial value of the rest, so it
/// has no borders of its own.
fn table_box(state: &MountedUIInstance, parent: u32) -> TableBox {
    let style = state.style(parent);
    TableBox {
        role: TableRole::Table(TableFormat {
            layout: TableLayout::default(),
            border_collapse: style.border_collapse,
            border_spacing: style.border_spacing,
        }),
        border_styles: [BorderStyle::None; 4],
        collapse: false,
    }
}

/// Replace each run of table parts in `children`, the layout children of
/// `parent`, with an anonymous table holding the run, whose own child list
/// goes into `lists`. A run keeps the table it had while its first part
/// stays first.
pub(crate) fn wrap(
    state: &mut MountedUIInstance,
    parent: u32,
    children: Vec<taffy::NodeId>,
    lists: &mut HashMap<taffy::NodeId, Vec<taffy::NodeId>>,
) -> Vec<taffy::NodeId> {
    let mut old = Vec::new();
    let mut index = 0;
    while index < state.anonymous_tables.tables.len() {
        let table = &state.anonymous_tables.tables[index];
        if table.parent == parent || !state.is_live(table.parent) {
            old.push(state.anonymous_tables.tables.swap_remove(index));
        } else {
            index += 1;
        }
    }
    for table in &old {
        for part in &table.parts {
            state.inline_layout.node_boxes.remove(part);
        }
    }

    let mut wrapped = Vec::with_capacity(children.len());
    let mut run: Vec<taffy::NodeId> = Vec::new();
    let wraps = !holds_table_parts(state.style(parent).display);
    for child in children.into_iter().map(Some).chain(std::iter::once(None)) {
        let part = child.filter(|&child| {
            let dom = state.layout_tree.node_data(child).dom_index;
            wraps && dom != parent && is_table_part(state.style(dom).display)
        });
        if let Some(part) = part {
            run.push(part);
            continue;
        }
        if !run.is_empty() {
            let parts: Vec<u32> = run
                .iter()
                .map(|&node| state.layout_tree.node_data(node).dom_index)
                .collect();
            let node = match old
                .iter()
                .position(|table| table.parent == parent && table.first == parts[0])
            {
                Some(reused) => old.swap_remove(reused).node,
                None => {
                    let node = state.layout_tree.add_node(
                        taffy::Style {
                            display: taffy::Display::FlowRoot,
                            item_is_table: true,
                            ..Default::default()
                        },
                        parent,
                    );
                    let part = table_box(state, parent);
                    state.layout_tree.set_table_box(node, Some(part));
                    node
                }
            };
            lists.insert(node, std::mem::take(&mut run));
            wrapped.push(node);
            state.anonymous_tables.tables.push(AnonymousTable {
                parent,
                first: parts[0],
                node,
                parts,
            });
        }
        wrapped.extend(child);
    }
    for table in old {
        state.layout_tree.remove_node(table.node);
    }
    wrapped
}

/// Whether the table parts among the children of `parent` are no longer
/// the ones its anonymous tables wrap, after a restyle changed a display.
pub(crate) fn moved(state: &MountedUIInstance, parent: u32) -> bool {
    let view = state.view();
    let mut parts: Vec<u32> = if holds_table_parts(view.style(parent).display) {
        Vec::new()
    } else {
        view.element_children(parent)
            .filter(|&child| {
                is_table_part(view.style(child).display)
                    && !state.inline_layout.manages(child)
                    && !state.inline_layout.box_owner.contains_key(&child)
            })
            .collect()
    };
    let mut wrapped: Vec<u32> = state
        .anonymous_tables
        .tables
        .iter()
        .filter(|table| table.parent == parent)
        .flat_map(|table| table.parts.iter().copied())
        .collect();
    parts.sort_unstable();
    wrapped.sort_unstable();
    parts != wrapped
}

/// Keep each anonymous table's longhands in step with its parent's.
pub(super) fn sync(state: &mut MountedUIInstance) {
    let changes: Vec<_> = state
        .anonymous_tables
        .tables
        .iter()
        .map(|table| (table.node, table_box(state, table.parent)))
        .filter(|&(node, part)| state.layout_tree.table_box(node) != Some(part))
        .collect();
    for (node, part) in changes {
        state.layout_tree.set_table_box(node, Some(part));
    }
}

/// Give each wrapped part its box relative to the element it is a child
/// of: where table layout put it inside its anonymous table, moved by
/// where the table sits.
pub(super) fn place(state: &mut MountedUIInstance) {
    for table in &state.anonymous_tables.tables {
        let origin = state.layout_tree.layout(table.node);
        for child in state.layout_tree.children(table.node) {
            let local = state.layout_tree.layout(child);
            state.inline_layout.node_boxes.insert(
                state.layout_tree.node_data(child).dom_index,
                Rect {
                    x: origin.x + local.x,
                    y: origin.y + local.y,
                    ..local
                },
            );
        }
    }
}
