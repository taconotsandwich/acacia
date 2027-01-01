use std::sync::Arc;

use acacia_ecs::World;
use acacia_ui_core::node_document::UIListLayout;
use acacia_ui_layout::computed_to_taffy;

use crate::components::UILayoutState;
use crate::ecs_dom::UIWorldViews;
use crate::mounted::MountedUIInstance;

pub fn prepare(world: &World, state: &mut MountedUIInstance) {
    super::tables::prepare(world, state);
    let views_arc = Arc::clone(&state.collection_views);
    for (index, view) in views_arc.iter().enumerate() {
        let Some(layout) = state.virtual_list_layout(world, index, view.element) else {
            continue;
        };
        let Some(parent) = world.get::<UILayoutState>(view.element).and_then(|l| l.taffy_node) else {
            continue;
        };
        if state.style(world, view.element).position == acacia_ui_style::Position::Static {
            let mut parent_style = computed_to_taffy(&state.style(world, view.element));
            parent_style.position = taffy::Position::Relative;
            state.layout_tree.set_style(parent, parent_style);
        }
        let Some((spacer_style, existing_spacer)) = state.collections.projection(index).map(|projection| {
            (
                taffy::Style {
                    size: taffy::Size {
                        width: taffy::Dimension::length(0.0),
                        height: taffy::Dimension::length((projection.rows.total() - projection.rows.origin).max(0.0)),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                projection.rows.spacer,
            )
        }) else {
            continue;
        };
        let spacer = match existing_spacer {
            Some(spacer) => {
                state.layout_tree.set_style(spacer, spacer_style);
                spacer
            }
            None => {
                let spacer = state.layout_tree.add_anonymous_node(spacer_style, view.element);
                if let Some(projection) = state.collections.projection_mut(index) {
                    projection.rows.spacer = Some(spacer);
                }
                spacer
            }
        };
        let mut children = {
            let world_views = UIWorldViews::new(world);
            let tree = world_views.tree(state);
            let authored = state
                .authored_children
                .get(&view.element)
                .map_or(&[][..], Vec::as_slice);
            let mut children: Vec<_> = authored.iter().filter_map(|&node| tree.taffy_node(node)).collect();
            children.push(spacer);
            children.extend(
                tree.children(view.element)
                    .iter()
                    .filter(|node| !authored.contains(node))
                    .filter_map(|&node| tree.taffy_node(node)),
            );
            children
        };
        state.generated.bracket(view.element, &mut children);
        state.layout_tree.set_children(parent, &children);
        let parent_width = state.layout_tree.layout(parent).width();
        let row_updates: Vec<_> = {
            let world_views = UIWorldViews::new(world);
            let tree = world_views.tree(state);
            state
                .collections
                .projection(index)
                .map(|projection| {
                    projection
                        .mounted
                        .iter()
                        .zip(&projection.rows.indices)
                        .filter_map(|((_, item), &logical)| {
                            let taffy = tree.taffy_node(item.root)?;
                            let computed = tree.try_style(item.root)?;
                            let item_depth = tree.item_depth(item.root);
                            let mut style = computed_to_taffy(computed);
                            style.position = taffy::Position::Absolute;
                            style.inset.top = taffy::LengthPercentageAuto::length(projection.rows.offsets[logical]);
                            style.inset.left =
                                taffy::LengthPercentageAuto::length(item_depth.unwrap_or(0) as f32 * 16.0);
                            if item_depth.is_some() {
                                let padding = computed.padding.left.resolve(parent_width);
                                style.padding.left = taffy::LengthPercentage::length(padding + 16.0);
                            }
                            style.inset.right = taffy::LengthPercentageAuto::length(0.0);
                            if let UIListLayout::Fixed { height, .. } = layout {
                                style.box_sizing = taffy::BoxSizing::BorderBox;
                                style.size.height = taffy::Dimension::length(height);
                                style.min_size.height = taffy::LengthPercentageAuto::length(height);
                                style.max_size.height = taffy::LengthPercentageAuto::length(height);
                            }
                            Some((taffy, style))
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        for (taffy, style) in row_updates {
            state.layout_tree.set_style(taffy, style);
        }
    }
}

pub fn settle(world: &mut World, state: &mut MountedUIInstance) -> bool {
    let views = Arc::clone(&state.collection_views);
    let templates = Arc::clone(&state.item_templates);
    let mut changed = super::tables::settle(world, state);
    for (index, view) in views.iter().enumerate() {
        let Some(layout) = state.virtual_list_layout(world, index, view.element) else {
            continue;
        };
        if matches!(layout, UIListLayout::Variable { .. }) {
            let measured: Vec<_> = state
                .collections
                .projection(index)
                .map(|projection| {
                    projection
                        .mounted
                        .iter()
                        .zip(&projection.rows.indices)
                        .filter_map(|((_, item), &logical)| {
                            let id = world.get::<UILayoutState>(item.root)?.taffy_node?;
                            Some((logical, state.layout_tree.layout(id).height()))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let Some(offset) = world.get::<UILayoutState>(view.element).map(|l| l.scroll_offset()[1]) else {
                continue;
            };
            let next_offset = state
                .collections
                .projection_mut(index)
                .and_then(|projection| projection.rows.measure(&measured, offset));
            if let Some(offset) = next_offset
                && let Some(mut layout_state) = world.get_component_mut::<UILayoutState>(view.element)
            {
                let x = layout_state.scroll_offset()[0];
                layout_state.set_scroll_offset([x, offset]);
                changed = true;
            }
        }
        let records = state.collection_records(view.collection).unwrap_or_default().to_vec();
        let Some(template) = templates.get(view.template as usize) else {
            continue;
        };
        let (attached, wrote) = state.project_view(world, index, view.element, template, &records, None);
        changed |= attached || wrote;
    }
    if changed {
        state.settle_layout_structure(world);
    }
    changed
}
