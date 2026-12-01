//! The per-frame half of CSS transitions: advancing what a restyle started.
//!
//! Which longhands move, and what each movement is worth, is decided when the
//! style is resolved; this is what a frame does with the movements that are
//! already running. It writes through the one sampler beside the property
//! registry, so a transition costs exactly what the longhand it moves says it
//! costs and nothing here decides that for itself.
//!
//! A movement's beginning, after its delay, and its end are reported here as
//! transition events, from the elements something listens to. A property under
//! an immediate style reports nothing: its value is not the movement's.

use acacia_app::Time;
use acacia_ecs::{Resource, World};
use acacia_ui_api::{UiEventId, UiEventKey, UiEventPhase};
use acacia_ui_layout::{DirtyFlags, computed_to_taffy};
use acacia_ui_style::UiDamage;
use acacia_ui_style::animation::{self, Composited};

use super::motion_events;
use crate::mounted::{MountedUiInstance, UiDocumentStore};

/// The node list a canvas's tick reuses, rather than allocating one a frame.
#[derive(Default)]
pub struct UiTransitionScratch {
    pub empty_nodes: Vec<u32>,
}

impl Resource for UiTransitionScratch {}

pub fn ui_transition_system(world: &mut World) {
    let mut scratch = world.remove_resource::<UiTransitionScratch>().unwrap_or_default();

    {
        let resources = world.resources();
        let time = resources.borrow::<Time>();
        let mut stream_queue = resources.borrow_mut::<acacia_events::EngineEventQueue>();
        let mut stream = stream_queue.as_deref_mut().map(crate::action_events::UiActionSink::new);
        if let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() {
            for (&canvas, state) in store.iter_mut() {
                let time_secs = super::clock_time_secs(time.as_deref(), state.clock);
                tick_transitions_for_canvas(state, time_secs, &mut scratch.empty_nodes);
                motion_events::publish(state, stream.as_mut(), canvas);
            }
        }
    }

    world.insert_resource(scratch);
}

pub fn tick_transitions_for_canvas(state: &mut MountedUiInstance, time_secs: f64, empty_nodes: &mut Vec<u32>) {
    empty_nodes.clear();
    let mut owed = Vec::new();
    let MountedUiInstance {
        dom,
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
        // Whether anything hears this node's movements, asked once a movement
        // has something to say.
        let mut heard = None;

        transitions.retain_mut(|active| {
            let held = match &active.segment.target {
                acacia_ui_style::AnimationTarget::Longhand(id) => node.immediate_styles.contains(id),
                acacia_ui_style::AnimationTarget::MaterialProperty(name) => node.holds_material_property(name),
            };
            if held {
                return active.elapsed(time_secs) < active.segment.duration_secs;
            }
            // A held movement has not begun for anyone watching: it begins on
            // the first frame its value shows, if it shows at all.
            let begins = active.begins(time_secs);
            let sample = animation::sample(&mut node.computed_style, &active.segment, active.elapsed(time_secs));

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

            let edges = [(begins, UiEventPhase::Start), (!sample.running, UiEventPhase::End)];
            for (crossed, phase) in edges {
                if crossed && *heard.get_or_insert_with(|| motion_events::heard(dom, node_idx, UiEventId::Transition)) {
                    owed.push((
                        node_idx,
                        UiEventKey::transition(active.segment.target.event_property(), phase),
                    ));
                }
            }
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
    for (node, key) in owed {
        motion_events::owe(state, node, key);
    }
}
