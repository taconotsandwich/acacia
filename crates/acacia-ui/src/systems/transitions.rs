//! The per-frame half of CSS transitions: advancing what a restyle started.
//!
//! Which longhands move, and what each movement is worth, is decided when the
//! style is resolved; this is what a frame does with the movements that are
//! already running. It writes through the one sampler beside the property
//! registry, so a transition costs exactly what the longhand it moves says it
//! costs and nothing here decides that for itself.

use acacia_app::Time;
use acacia_ecs::{Resource, World};
use acacia_ui_layout::{DirtyFlags, computed_to_taffy};
use acacia_ui_style::UiDamage;
use acacia_ui_style::animation::{self, Composited};

use crate::mounted::{MountedUiInstance, UiDocumentStore};

/// The node list a canvas's tick reuses, rather than allocating one a frame.
#[derive(Default)]
pub(crate) struct UiTransitionScratch {
    pub(crate) empty_nodes: Vec<u32>,
}

impl Resource for UiTransitionScratch {}

pub fn ui_transition_system(world: &mut World) {
    let time_secs = world.get_resource::<Time>().map_or(0.0, |t| t.total_secs());
    let mut scratch = world
        .remove_resource::<UiTransitionScratch>()
        .unwrap_or_default();

    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        world.insert_resource(scratch);
        return;
    };

    for (_entity, state) in store.iter_mut() {
        scratch.empty_nodes.clear();
        tick_transitions_for_canvas(state, time_secs, &mut scratch.empty_nodes);
    }

    world.insert_resource(scratch);
}

pub(crate) fn tick_transitions_for_canvas(
    state: &mut MountedUiInstance,
    time_secs: f64,
    empty_nodes: &mut Vec<u32>,
) {
    empty_nodes.clear();
    let MountedUiInstance {
        nodes,
        transitions,
        layout_tree,
        compositor_opacity,
        inline_layout,
        ..
    } = state;
    for (&node_idx, transitions) in transitions.iter_mut() {
        let node = match nodes.get_mut(node_idx as usize) {
            Some(node) => node,
            None => {
                empty_nodes.push(node_idx);
                continue;
            }
        };

        let mut any_layout = false;
        let mut any_paint = false;

        transitions.retain(|active| {
            if node.immediate_styles.contains(&active.segment.property) {
                return active.elapsed(time_secs) < active.segment.duration_secs;
            }
            let sample = animation::sample(
                &mut node.computed_style,
                &active.segment,
                active.elapsed(time_secs),
            );

            // A promoted property is carried by the compositor as a separate
            // multiplier while it moves, and handed back when it stops.
            match sample.composited {
                Composited::No => {}
                Composited::Multiply(value) => {
                    compositor_opacity.insert(node_idx, value);
                }
                Composited::Done => {
                    compositor_opacity.remove(&node_idx);
                }
            }

            any_layout |= sample.damage.contains(UiDamage::LAYOUT);
            any_paint |= sample.damage.contains(UiDamage::PAINT);
            sample.running
        });

        if any_paint || any_layout {
            node.mark(DirtyFlags::PAINT_DIRTY);
        }
        if any_layout {
            inline_layout.invalidate_inputs(node_idx);
            node.mark(DirtyFlags::LAYOUT_DIRTY);
            // Also update the taffy style so layout reflects the
            // interpolated value.
            let taffy_style = computed_to_taffy(&node.computed_style);
            if let Some(taffy_id) = node.taffy_node {
                layout_tree.set_style(taffy_id, taffy_style);
            }
        }

        if transitions.is_empty() {
            empty_nodes.push(node_idx);
        }
    }

    for idx in empty_nodes.drain(..) {
        transitions.remove(&idx);
    }
}
