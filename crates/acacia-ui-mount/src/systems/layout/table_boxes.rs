//! Marks the part each box plays in an HTML table on its layout node.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_layout::{DirtyFlags, TableSpans, table_box};
use acacia_ui_style::Display;

use crate::MountedUIInstance;
use crate::ecs_dom::{UITreeView, UIWorldViews};

pub(super) fn sync(world: &World, state: &mut MountedUIInstance) {
    let changes: Vec<_> = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        view.pre_order()
            .filter_map(|index| {
                let taffy = view.taffy_node(index)?;
                let style = view.style(index);
                let display = style.display;
                let part =
                    if view.is_element(index) && is_table_part(display) && !in_collection_table(view, state, index) {
                        table_box(style, spans(view, index, display))
                    } else {
                        None
                    };
                (state.layout_tree.table_box(taffy) != part).then_some((taffy, part))
            })
            .collect()
    };
    for (taffy, part) in changes {
        state.layout_tree.set_table_box(taffy, part);
    }
    super::anonymous_tables::sync(world, state);
}

/// Repaint every cell of the table the part at `index` is in, when the
/// part's border colours or styles change in the collapsing border model.
pub(in crate::systems) fn repaint_collapsed_cells(
    world: &mut World,
    state: &mut MountedUIInstance,
    index: Entity,
    old: &acacia_ui_style::ComputedStyle,
) {
    let cells: Vec<Entity> = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let style = view.style(index);
        let collapsed =
            |style: &acacia_ui_style::ComputedStyle| style.border_collapse == acacia_ui_style::BorderCollapse::Collapse;
        if !is_table_part(style.display)
            || !(collapsed(style) || collapsed(old))
            || (style.border_color == old.border_color && style.border_style == old.border_style)
        {
            return;
        }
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
                if view.is_element(child) {
                    if view.style(child).display == Display::TableCell {
                        cells.push(child);
                    }
                    pending.push(child);
                }
            }
        }
        cells
    };
    for cell in cells {
        state.mark_local(world, cell, DirtyFlags::PAINT_DIRTY);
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

fn in_collection_table(view: UITreeView<'_, '_>, state: &MountedUIInstance, index: Entity) -> bool {
    let mut cursor = Some(index);
    while let Some(node) = cursor {
        if matches!(view.style(node).display, Display::Table | Display::InlineTable) {
            return state.tables.iter().any(|table| table.view == node);
        }
        cursor = view.parent(node);
    }
    false
}

fn spans(view: UITreeView<'_, '_>, index: Entity, display: Display) -> TableSpans {
    let number = |name: &str| {
        view.value(index, name)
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

pub(in crate::systems) fn order_table_layers(
    tree: UITreeView<'_, '_>,
    table: Entity,
    blocks: &mut [crate::systems::geometry::stacking::BlockEntry],
) {
    use crate::systems::geometry::stacking::BlockEntry;

    let layer = |entry: &BlockEntry| {
        let node = match entry {
            BlockEntry::Element(placement) => placement.idx,
            BlockEntry::Generated(placed) => placed.owner,
        };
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
