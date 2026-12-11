use crate::mounted::MountedUiInstance;
use acacia_ui_core::compiled::collection::CompiledListLayout;
use acacia_ui_layout::computed_to_taffy;
use std::sync::Arc;

/// Rows use the same layout nodes and recycler as every collection. Only
/// their vertical placement and the unmaterialized extent are derived here.
pub fn prepare(state: &mut MountedUiInstance) {
    super::tables::prepare(state);
    let views = Arc::clone(&state.collection_views);
    for (index, view) in views.iter().enumerate() {
        let Some(layout) = state.virtual_list_layout(index, view.element) else {
            continue;
        };
        let Some(parent) = state.view().live_node(view.element).and_then(|n| n.state().taffy_node) else {
            continue;
        };
        if state.style(view.element).position == acacia_ui_style::Position::Static {
            let mut parent_style = computed_to_taffy(state.style(view.element));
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
                let spacer = state.layout_tree.add_node(spacer_style, view.element);
                if let Some(projection) = state.collections.projection_mut(index) {
                    projection.rows.spacer = Some(spacer);
                }
                spacer
            }
        };
        let authored = &state.authored_children[view.element as usize];
        let mut children: Vec<_> = authored
            .iter()
            .filter_map(|&node| state.view().live_node(node).and_then(|n| n.state().taffy_node))
            .collect();
        children.push(spacer);
        children.extend(
            state
                .view()
                .children(view.element)
                .iter()
                .filter(|node| !authored.contains(node))
                .filter_map(|&node| state.view().live_node(node).and_then(|n| n.state().taffy_node)),
        );
        state.generated.bracket(view.element, &mut children);
        state.layout_tree.set_children(parent, &children);
        let parent_width = state.layout_tree.layout(parent).width;
        let row_updates: Vec<_> = state
            .collections
            .projection(index)
            .map(|projection| {
                projection
                    .mounted
                    .iter()
                    .zip(&projection.rows.indices)
                    .filter_map(|((_, item), &logical)| {
                        let live = state.view().live_node(projection.items[*item].root)?;
                        let node = live.state();
                        let taffy = node.taffy_node?;
                        let mut style = computed_to_taffy(&node.computed_style);
                        style.position = taffy::Position::Absolute;
                        style.inset.top = taffy::LengthPercentageAuto::length(projection.rows.offsets[logical]);
                        style.inset.left =
                            taffy::LengthPercentageAuto::length(node.item_depth.unwrap_or(0) as f32 * 16.0);
                        if node.item_depth.is_some() {
                            let padding = node.computed_style.padding.left.resolve(parent_width);
                            style.padding.left = taffy::LengthPercentage::length(padding + 16.0);
                        }
                        style.inset.right = taffy::LengthPercentageAuto::length(0.0);
                        if let CompiledListLayout::Fixed { height, .. } = layout {
                            style.box_sizing = taffy::BoxSizing::BorderBox;
                            style.size.height = taffy::Dimension::length(height);
                            style.min_size.height = taffy::LengthPercentageAuto::length(height);
                            style.max_size.height = taffy::LengthPercentageAuto::length(height);
                        }
                        Some((taffy, style))
                    })
                    .collect()
            })
            .unwrap_or_default();
        for (taffy, style) in row_updates {
            state.layout_tree.set_style(taffy, style);
        }
    }
}

/// Measurements and viewport size settle before this layout is presented.
/// Keeping the first visible record's key and intra-row position makes an
/// estimate correction or a reorder leave the content under the same pixel.
pub fn settle(state: &mut MountedUiInstance) -> bool {
    let views = Arc::clone(&state.collection_views);
    let templates = Arc::clone(&state.item_templates);
    let mut changed = super::tables::settle(state);
    for (index, view) in views.iter().enumerate() {
        let Some(layout) = state.virtual_list_layout(index, view.element) else {
            continue;
        };
        if matches!(layout, CompiledListLayout::Variable { .. }) {
            let measured: Vec<_> = state
                .collections
                .projection(index)
                .map(|projection| {
                    projection
                        .mounted
                        .iter()
                        .zip(&projection.rows.indices)
                        .filter_map(|((_, item), &logical)| {
                            let id = state
                                .view()
                                .live_node(projection.items[*item].root)?
                                .state()
                                .taffy_node?;
                            Some((logical, state.layout_tree.layout(id).height))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let Some(offset) = state.view().live_node(view.element).map(|n| n.state().scroll_offset[1]) else {
                continue;
            };
            let next_offset = state
                .collections
                .projection_mut(index)
                .and_then(|projection| projection.rows.measure(&measured, offset));
            if let Some(offset) = next_offset
                && let Some(mut live) = state.live_node_mut(view.element)
            {
                live.state_mut().scroll_offset[1] = offset;
                changed = true;
            }
        }
        let records = state.collection_records(view.collection).unwrap_or_default().to_vec();
        let Some(template) = templates.get(view.template as usize) else {
            continue;
        };
        let (attached, wrote) = state.project_view(index, view.element, template, &records, None);
        changed |= attached || wrote;
    }
    if changed {
        state.settle_layout_structure();
    }
    changed
}
