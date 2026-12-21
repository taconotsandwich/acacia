//! When a box that scrolled comes to rest.
//!
//! Every movement a box publishes leaves it unsettled. It settles at the end
//! of the first frame in which nothing holds it: no tween scroll motion carries
//! it, no trackpad gesture or touch pan has it until the fingers lift, and no
//! pointer holds its bar.

use acacia_core::Entity;
use acacia_ecs::World;

use crate::mounted::MountedUIInstance;

/// Remember that `node` moved, so it says when it comes to rest.
pub fn moved(state: &mut MountedUIInstance, node: Entity) {
    state.wheel_boxes.entry(node).or_default().unsettled = true;
}

/// Settle every unsettled box on `state` that nothing holds any more, and
/// answer them, so the caller says each came to rest.
pub fn settle(world: &World, canvas: Entity, state: &mut MountedUIInstance) -> Vec<Entity> {
    let grabbed = state.scrollbar_grab.map(|grab| grab.node);
    let active: Vec<Entity> = state
        .wheel_boxes
        .iter()
        .filter_map(|(&node, held)| {
            let holding = held.captured || held.panned || held.needs_snap || grabbed == Some(node);
            (held.unsettled && !holding).then_some(node)
        })
        .collect();
    let mut settled = Vec::new();
    for node in active {
        if super::has_motion(world, canvas, state, node) {
            continue;
        }
        if let Some(held) = state.wheel_boxes.get_mut(&node) {
            held.unsettled = false;
            settled.push(node);
        }
    }
    state.wheel_boxes.retain(|_, held| !held.idle());
    settled
}
