//! What a touch pan leaves the boxes it moved.
//!
//! A pan moves a box through the same seam a stepping key does, and each box
//! it moves holds it until the finger lifts, remembering how far the pan moved
//! it and when. Lifting the finger flings every box the pan was still moving
//! at the speed it last moved, with the fling a trackpad's lifted fingers
//! start, so the box slows by the same deceleration and stops at its end the
//! same way. A pan that is cancelled, or held still for longer than the fling
//! window before it lifts, leaves its boxes where they are.

use super::super::area;
use super::fling;
use crate::mounted::MountedUiInstance;

/// Remember that a touch pan moved each box in `moved` by the pixels beside
/// it at `now`, and stop whatever the box was doing before.
pub fn follow(state: &mut MountedUiInstance, moved: &[(u32, [f32; 2])], now: f64) {
    for &(node, took) in moved {
        let needs_snap = super::super::snap::snap_axes(state.view().style(node)).is_some();
        let held = state.wheel_boxes.entry(node).or_default();
        if !held.panned {
            held.panned = true;
            held.recent.clear();
        }
        held.motion = None;
        held.needs_snap = needs_snap;
        held.sample(now, took);
    }
}

/// Let go of every box a touch pan held: fling it on when the finger
/// `lifted` within [`FLING_WINDOW`](super::FLING_WINDOW) of the pan last
/// moving it, and leave it where it is otherwise.
pub fn release(state: &mut MountedUiInstance, lifted: bool, now: f64) {
    let panned: Vec<u32> = state
        .wheel_boxes
        .iter()
        .filter_map(|(&node, held)| held.panned.then_some(node))
        .collect();
    for node in panned {
        let area = area(state.scroll_view(), node);
        let mut held = state.wheel_boxes.remove(&node).unwrap_or_default();
        held.panned = false;
        if lifted
            && let Some(area) = area
            && let Some(from) = state.view().live_node(node).map(|live| live.state().scroll_offset)
        {
            fling(state, node, &area, &mut held, from, now);
        }
        held.recent.clear();
        if !held.idle() {
            state.wheel_boxes.insert(node, held);
        }
    }
}
