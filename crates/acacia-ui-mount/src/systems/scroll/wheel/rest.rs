//! When a box that scrolled comes to rest.
//!
//! Every movement a box publishes leaves it unsettled. It settles at the end
//! of the first frame in which nothing holds it: no glide or fling carries it,
//! no trackpad gesture or touch pan has it until the fingers lift, and no
//! pointer holds its bar. That frame says so once, however many movements
//! came before, so a glide, a fling or a drag ends in one `End` while a jump
//! that nothing holds ends on the frame it moved.

use crate::mounted::MountedUiInstance;

/// Remember that `node` moved, so it says when it comes to rest.
pub fn moved(state: &mut MountedUiInstance, node: u32) {
    state.wheel_boxes.entry(node).or_default().unsettled = true;
}

/// Settle every unsettled box on `state` that nothing holds any more, and
/// answer them, so the caller says each came to rest.
pub fn settle(state: &mut MountedUiInstance) -> Vec<u32> {
    let grabbed = state.scrollbar_grab.map(|grab| grab.node);
    let mut settled = Vec::new();
    for (&node, held) in &mut state.wheel_boxes {
        let holding = held.captured || held.panned || held.motion.is_some() || held.needs_snap;
        if held.unsettled && !holding && grabbed != Some(node) {
            held.unsettled = false;
            settled.push(node);
        }
    }
    state.wheel_boxes.retain(|_, held| !held.idle());
    settled
}
