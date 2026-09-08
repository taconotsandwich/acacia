//! Writing a formatted inline context back into the canvas state.
//!
//! Formatting works in the context's own coordinate space; installing is what
//! places those results in the document: boxes relative to each node's parent,
//! fragments relative to their own box, shapes relative to the node they paint
//! in, and one measure key per shaped node so a later frame can tell whether
//! the shape it holds is still the right one.

use acacia_ui_layout::LayoutResult;

use crate::mounted::MountedUiInstance;

use super::format::FormattedContext;
use super::geometry::{inline_parent_origin, translate_shape};

pub(super) fn install_context(
    state: &mut MountedUiInstance,
    root: u32,
    context_layout: LayoutResult,
    mut formatted: FormattedContext,
) {
    let context_offset = [context_layout.x, context_layout.y];
    for rect in formatted.node_boxes.values_mut() {
        rect.x += context_offset[0];
        rect.y += context_offset[1];
    }
    for fragments in formatted.fragments.values_mut() {
        for fragment in fragments {
            fragment.x += context_offset[0];
            fragment.y += context_offset[1];
        }
    }
    for shape in formatted.shapes.values_mut() {
        translate_shape(shape, context_offset[0], context_offset[1]);
    }

    let global_boxes = formatted.node_boxes.clone();
    for (node, global) in &global_boxes {
        if *node == root {
            continue;
        }
        let parent_origin = inline_parent_origin(state, root, *node, &global_boxes);
        state.inline_layout.node_boxes.insert(
            *node,
            LayoutResult {
                x: global.x - parent_origin[0],
                y: global.y - parent_origin[1],
                width: global.width,
                height: global.height,
            },
        );
    }

    for (node, fragments) in formatted.fragments {
        if node == root {
            continue;
        }
        let Some(global_box) = global_boxes.get(&node) else {
            continue;
        };
        state.inline_layout.fragments.insert(
            node,
            fragments
                .into_iter()
                .map(|fragment| LayoutResult {
                    x: fragment.x - global_box.x,
                    y: fragment.y - global_box.y,
                    width: fragment.width,
                    height: fragment.height,
                })
                .collect(),
        );
    }

    let managed_text: Vec<u32> = state
        .inline_layout
        .managed_by
        .iter()
        .filter_map(|(node, owner)| {
            (*owner == root && state.text_at(*node).is_some()).then_some(*node)
        })
        .chain(std::iter::once(root))
        .collect();
    for node in managed_text {
        state.shaped_text.remove(&node);
        state.shaped_text_keys.remove(&node);
        state.shaped_text_atlas_keys.remove(&node);
    }

    // The context root is the block container these lines belong to, so it is
    // the one whose `text-overflow` every shape in it was cut with.
    let overflow =
        super::super::layout::line_overflow(state.style(root).text_overflow, context_layout.width);
    // The base direction is the block container's too: it is what the lines of
    // this context were shaped under, whatever direction a span inside states.
    let direction = super::super::layout::text_direction(state.style(root));
    for (node, mut shape) in formatted.shapes {
        let Some(global_box) = global_boxes.get(&node) else {
            continue;
        };
        if node != root {
            translate_shape(&mut shape, -global_box.x, -global_box.y);
        }
        shape.width = global_box.width;
        shape.height = global_box.height;
        let text = state.text_at(node).unwrap_or_default();
        let key = super::super::layout::text_measure_key(
            node,
            super::super::layout::width_bucket(context_layout.width),
            text,
            state.style(node),
            direction,
            overflow,
        );
        state.shaped_text.insert(node, shape);
        state.shaped_text_keys.insert(node, key);
        state.shaped_text_atlas_keys.remove(&node);
    }

    state
        .inline_layout
        .contexts
        .get_mut(&root)
        .expect("inline context must remain installed")
        .intrinsic_size = formatted.intrinsic_size;
}
