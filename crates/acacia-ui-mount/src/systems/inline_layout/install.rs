//! Writing a formatted inline context back into the canvas state.
//!
//! Formatting works in the context's own coordinate space; installing is what
//! places those results in the document: boxes relative to each node's parent,
//! fragments relative to their own box, the fragments of generated content's
//! inline boxes and shapes relative to the node they paint in, and one measure
//! key per shaped node so a later frame can tell whether the shape it holds is
//! still the right one.

use acacia_core::Rect;
use acacia_ui_style::PseudoElement;

use crate::mounted::MountedUIInstance;

use super::format::FormattedContext;
use super::geometry::{inline_parent_origin, translate_shape};

pub(crate) struct InstalledContext {
    revision: u64,
    placement: [u32; 3],
    nodes: Vec<u32>,
    shapes: Vec<u32>,
}

fn placement(layout: Rect) -> [u32; 3] {
    [layout.x, layout.y, layout.width].map(f32::to_bits)
}

pub(super) fn is_current(state: &MountedUIInstance, root: u32, run_index: usize, revision: u64, layout: Rect) -> bool {
    state
        .inline_layout
        .installed
        .get(&(root, run_index))
        .is_some_and(|installed| installed.revision == revision && installed.placement == placement(layout))
}

/// Take everything `root`'s contexts installed back out of the document.
pub(super) fn discard_context(state: &mut MountedUIInstance, root: u32) {
    let keys: Vec<_> = state
        .inline_layout
        .installed
        .keys()
        .copied()
        .filter(|&(node, _)| node == root)
        .collect();
    for (_, run_index) in keys {
        discard_context_run(state, root, run_index);
    }
}

fn discard_context_run(state: &mut MountedUIInstance, root: u32, run_index: usize) {
    let Some(installed) = state.inline_layout.installed.remove(&(root, run_index)) else {
        return;
    };
    for node in installed.nodes {
        state.placements.invalidate(node);
        state.inline_layout.node_boxes.remove(&node);
        state.inline_layout.fragments.remove(&node);
        for slot in PseudoElement::BOXES {
            state.inline_layout.generated_fragments.remove(&(node, slot));
        }
        if let Some(mut live) = state.live_node_mut(node) {
            live.mark_local(acacia_ui_layout::DirtyFlags::PAINT_DIRTY);
        }
    }
    for node in installed.shapes {
        state.shaped_text.remove(&node);
        state.shaped_text_keys.remove(&node);
        state.shaped_text_atlas_keys.remove(&node);
        if let Some(mut live) = state.live_node_mut(node) {
            live.mark_local(acacia_ui_layout::DirtyFlags::PAINT_DIRTY);
        }
    }
}

pub(super) fn install_context(
    state: &mut MountedUIInstance,
    root: u32,
    run_index: usize,
    revision: u64,
    context_layout: Rect,
    mut formatted: FormattedContext,
) {
    discard_context_run(state, root, run_index);
    let mut nodes: Vec<_> = formatted
        .node_boxes
        .keys()
        .chain(formatted.shapes.keys())
        .chain(formatted.fragments.keys())
        .copied()
        .chain(formatted.generated_fragments.keys().map(|&(owner, _)| owner))
        .collect();
    nodes.sort_unstable();
    nodes.dedup();
    for &node in &nodes {
        state.placements.invalidate(node);
        if let Some(mut live) = state.live_node_mut(node) {
            live.mark_local(acacia_ui_layout::DirtyFlags::PAINT_DIRTY);
        }
    }
    state.inline_layout.installed.insert(
        (root, run_index),
        InstalledContext {
            revision,
            placement: placement(context_layout),
            nodes,
            shapes: formatted.shapes.keys().copied().collect(),
        },
    );
    let context_offset = [context_layout.x, context_layout.y];
    for rect in formatted.node_boxes.values_mut() {
        rect.x += context_offset[0];
        rect.y += context_offset[1];
    }
    for fragments in formatted
        .fragments
        .values_mut()
        .chain(formatted.generated_fragments.values_mut())
    {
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
            Rect {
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
                .map(|fragment| Rect {
                    x: fragment.x - global_box.x,
                    y: fragment.y - global_box.y,
                    width: fragment.width,
                    height: fragment.height,
                })
                .collect(),
        );
    }

    // A generated box's fragments are relative to its element's box, except
    // the context root's, which stay in the root's own space as its shape does.
    for ((owner, slot), fragments) in formatted.generated_fragments {
        let origin = if owner == root {
            [0.0, 0.0]
        } else if let Some(global_box) = global_boxes.get(&owner) {
            [global_box.x, global_box.y]
        } else {
            continue;
        };
        state.inline_layout.generated_fragments.insert(
            (owner, slot),
            fragments
                .into_iter()
                .map(|fragment| Rect {
                    x: fragment.x - origin[0],
                    y: fragment.y - origin[1],
                    width: fragment.width,
                    height: fragment.height,
                })
                .collect(),
        );
    }

    // The context root is the block container these lines belong to, so it is
    // the one whose `text-overflow` every shape in it was cut with.
    let root_style = state.style(root);
    let overflow =
        super::super::layout::line_overflow(root_style.text_overflow, root_style.overflow().x, context_layout.width);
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
        let style = state.style(node);
        let key = super::super::layout::text_measure_key(
            node,
            super::super::layout::width_bucket(context_layout.width),
            text,
            style,
            state.view().line_height(style, style.font_size),
            direction,
            overflow,
        );
        state.shaped_text.insert(node, shape);
        state.shaped_text_keys.insert(node, key);
        state.shaped_text_atlas_keys.remove(&node);
    }
}
