//! Writing a formatted inline context back into the canvas state.

use acacia_core::{Entity, Rect};
use acacia_ecs::World;
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::PseudoElement;

use crate::components::UITextState;
use crate::ecs_dom::UIWorldViews;
use crate::mounted::MountedUIInstance;

use super::format::FormattedContext;
use super::geometry::{inline_parent_origin, translate_shape};

pub(crate) struct InstalledContext {
    revision: u64,
    placement: [u32; 3],
    nodes: Vec<Entity>,
    shapes: Vec<Entity>,
}

fn placement(layout: Rect) -> [u32; 3] {
    [layout.x(), layout.y(), layout.width()].map(f32::to_bits)
}

pub(super) fn is_current(
    state: &MountedUIInstance,
    root: Entity,
    run_index: usize,
    revision: u64,
    layout: Rect,
) -> bool {
    state
        .inline_layout
        .installed
        .get(&(root, run_index))
        .is_some_and(|installed| installed.revision == revision && installed.placement == placement(layout))
}

pub(super) fn discard_context(world: &mut World, state: &mut MountedUIInstance, root: Entity) {
    let keys: Vec<_> = state
        .inline_layout
        .installed
        .keys()
        .copied()
        .filter(|&(node, _)| node == root)
        .collect();
    for (_, run_index) in keys {
        discard_context_run(world, state, root, run_index);
    }
}

fn discard_context_run(world: &mut World, state: &mut MountedUIInstance, root: Entity, run_index: usize) {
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
        state.mark_local(world, node, DirtyFlags::PAINT_DIRTY);
    }
    for node in installed.shapes {
        if let Some(mut text_state) = world.get_component_mut::<UITextState>(node) {
            text_state.shaped = None;
            text_state.measure_key = None;
            text_state.atlas_key = None;
        }
        state.mark_local(world, node, DirtyFlags::PAINT_DIRTY);
    }
}

/// One run of an inline context whose lines or place differ from what is
/// installed.
pub(super) struct OutdatedContext {
    pub(super) root: Entity,
    pub(super) run_index: usize,
    pub(super) revision: u64,
    pub(super) layout: Rect,
    pub(super) formatted: FormattedContext,
}

type ShapeWrite = (Entity, acacia_text::ShapedText, crate::canvas_state::TextMeasureKey);

/// Replace what `contexts` have installed with their new lines: everything
/// they held goes first, so a node one context hands to another keeps what the
/// other gives it.
pub(super) fn install_contexts(world: &mut World, state: &mut MountedUIInstance, contexts: Vec<OutdatedContext>) {
    if contexts.is_empty() {
        return;
    }
    for context in &contexts {
        discard_context_run(world, state, context.root, context.run_index);
    }
    for context in &contexts {
        claim_nodes(world, state, context);
    }
    let shape_writes: Vec<ShapeWrite> = {
        let views = UIWorldViews::new(world);
        contexts
            .into_iter()
            .flat_map(|context| install_context(&views, state, context))
            .collect()
    };
    let mut text_states = world.component_view_mut::<UITextState>();
    for (node, shape, key) in shape_writes {
        if let Some(mut text_state) = text_states.get_mut(node) {
            text_state.shaped = Some(shape);
            text_state.measure_key = Some(key);
            text_state.atlas_key = None;
        }
    }
}

/// Record the nodes `context` places and repaint them.
fn claim_nodes(world: &mut World, state: &mut MountedUIInstance, context: &OutdatedContext) {
    let formatted = &context.formatted;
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
        state.mark_local(world, node, DirtyFlags::PAINT_DIRTY);
    }
    state.inline_layout.installed.insert(
        (context.root, context.run_index),
        InstalledContext {
            revision: context.revision,
            placement: placement(context.layout),
            nodes,
            shapes: formatted.shapes.keys().copied().collect(),
        },
    );
}

/// Write the boxes and fragments of `context` into the canvas state, and
/// answer the text shapes its nodes are to show.
fn install_context(
    views: &UIWorldViews<'_>,
    state: &mut MountedUIInstance,
    context: OutdatedContext,
) -> Vec<ShapeWrite> {
    let OutdatedContext {
        root,
        layout: context_layout,
        mut formatted,
        ..
    } = context;
    let context_offset = [context_layout.x(), context_layout.y()];
    for rect in formatted.node_boxes.values_mut() {
        *rect = acacia_core::engine::rect(
            rect.x() + context_offset[0],
            rect.y() + context_offset[1],
            rect.width(),
            rect.height(),
        );
    }
    for fragments in formatted
        .fragments
        .values_mut()
        .chain(formatted.generated_fragments.values_mut())
    {
        for fragment in fragments {
            *fragment = acacia_core::engine::rect(
                fragment.x() + context_offset[0],
                fragment.y() + context_offset[1],
                fragment.width(),
                fragment.height(),
            );
        }
    }
    for shape in formatted.shapes.values_mut() {
        translate_shape(shape, context_offset[0], context_offset[1]);
    }

    let global_boxes = formatted.node_boxes.clone();
    let local_boxes: Vec<(Entity, Rect)> = {
        let view = views.tree(state);
        global_boxes
            .iter()
            .filter(|&(&node, _)| node != root)
            .map(|(&node, global)| {
                let parent_origin = inline_parent_origin(view, state, root, node, &global_boxes);
                (
                    node,
                    acacia_core::engine::rect(
                        global.x() - parent_origin[0],
                        global.y() - parent_origin[1],
                        global.width(),
                        global.height(),
                    ),
                )
            })
            .collect()
    };
    for (node, rect) in local_boxes {
        state.inline_layout.node_boxes.insert(node, rect);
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
                .map(|fragment| {
                    acacia_core::engine::rect(
                        fragment.x() - global_box.x(),
                        fragment.y() - global_box.y(),
                        fragment.width(),
                        fragment.height(),
                    )
                })
                .collect(),
        );
    }

    for ((owner, slot), fragments) in formatted.generated_fragments {
        let origin = if owner == root {
            [0.0, 0.0]
        } else if let Some(global_box) = global_boxes.get(&owner) {
            [global_box.x(), global_box.y()]
        } else {
            continue;
        };
        state.inline_layout.generated_fragments.insert(
            (owner, slot),
            fragments
                .into_iter()
                .map(|fragment| {
                    acacia_core::engine::rect(
                        fragment.x() - origin[0],
                        fragment.y() - origin[1],
                        fragment.width(),
                        fragment.height(),
                    )
                })
                .collect(),
        );
    }

    let view = views.tree(state);
    let root_style = view.style(root);
    let overflow = super::super::layout::line_overflow(
        root_style.text_overflow,
        root_style.overflow().x,
        context_layout.width(),
    );
    let direction = super::super::layout::text_direction(root_style);
    formatted
        .shapes
        .into_iter()
        .filter_map(|(node, mut shape)| {
            let global_box = global_boxes.get(&node)?;
            if node != root {
                translate_shape(&mut shape, -global_box.x(), -global_box.y());
            }
            shape.width = global_box.width();
            shape.height = global_box.height();
            let text = view.text(node).unwrap_or_default();
            let style = view.style(node);
            let key = super::super::layout::text_measure_key(
                node,
                super::super::layout::width_bucket(context_layout.width()),
                text,
                style,
                view.line_height(style, style.font_size),
                direction,
                overflow,
            );
            Some((node, shape, key))
        })
        .collect()
}
