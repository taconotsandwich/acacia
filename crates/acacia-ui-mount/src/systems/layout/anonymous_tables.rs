//! Anonymous table boxes (CSS 2.1 §17.2.1).

use std::collections::HashMap;

use acacia_core::{Entity, Rect};
use acacia_ecs::World;
use acacia_ui_layout::{TableBox, TableFormat, TableRole};
use acacia_ui_style::{BorderStyle, Display, TableLayout};

use crate::MountedUIInstance;
use crate::ecs_dom::UIWorldViews;

#[derive(Default)]
pub struct AnonymousTables {
    tables: Vec<AnonymousTable>,
}

struct AnonymousTable {
    parent: Entity,
    first: Entity,
    node: taffy::NodeId,
    parts: Vec<Entity>,
}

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

fn table_box(world: &World, state: &MountedUIInstance, parent: Entity) -> TableBox {
    let style = state.style(world, parent);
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

pub(crate) fn wrap(
    world: &World,
    state: &mut MountedUIInstance,
    parent: Entity,
    children: Vec<taffy::NodeId>,
    lists: &mut HashMap<taffy::NodeId, Vec<taffy::NodeId>>,
) -> Vec<taffy::NodeId> {
    let mut old = Vec::new();
    let mut index = 0;
    while index < state.anonymous_tables.tables.len() {
        let table = &state.anonymous_tables.tables[index];
        if table.parent == parent || !world.is_alive(table.parent) {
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
    let wraps = !holds_table_parts(state.style(world, parent).display);
    for child in children.into_iter().map(Some).chain(std::iter::once(None)) {
        let part = child.filter(|&child| {
            let dom = state.layout_tree.node_data(child).entity;
            wraps && dom != parent && is_table_part(state.style(world, dom).display)
        });
        if let Some(part) = part {
            run.push(part);
            continue;
        }
        if !run.is_empty() {
            let parts: Vec<Entity> = run
                .iter()
                .map(|&node| state.layout_tree.node_data(node).entity)
                .collect();
            let node = match old
                .iter()
                .position(|table| table.parent == parent && table.first == parts[0])
            {
                Some(reused) => old.swap_remove(reused).node,
                None => {
                    let node = state.layout_tree.add_anonymous_node(
                        taffy::Style {
                            display: taffy::Display::FlowRoot,
                            item_is_table: true,
                            ..Default::default()
                        },
                        parent,
                    );
                    let part = table_box(world, state, parent);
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

pub(crate) fn moved(world: &World, state: &MountedUIInstance, parent: Entity) -> bool {
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    let mut parts: Vec<Entity> = if holds_table_parts(view.style(parent).display) {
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
    let mut wrapped: Vec<Entity> = state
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

pub(super) fn sync(world: &World, state: &mut MountedUIInstance) {
    let changes: Vec<_> = state
        .anonymous_tables
        .tables
        .iter()
        .map(|table| (table.node, table_box(world, state, table.parent)))
        .filter(|&(node, part)| state.layout_tree.table_box(node) != Some(part))
        .collect();
    for (node, part) in changes {
        state.layout_tree.set_table_box(node, Some(part));
    }
}

pub(super) fn place(state: &mut MountedUIInstance) {
    for table in &state.anonymous_tables.tables {
        let origin = state.layout_tree.layout(table.node);
        for child in state.layout_tree.children(table.node) {
            let local = state.layout_tree.layout(child);
            state.inline_layout.node_boxes.insert(
                state.layout_tree.node_data(child).entity,
                Rect {
                    x: origin.x + local.x,
                    y: origin.y + local.y,
                    ..local
                },
            );
        }
    }
}
