//! What a touch pan leaves the boxes it moved.
//!
//! A pan moves a box through the same seam a stepping key does, and each box
//! it moves holds it until the finger lifts, remembering how far the pan moved
//! it and when. Lifting the finger flings every box the pan was still moving
//! through `UIMotionPort` with the same deceleration curve a trackpad fling uses.

use acacia_core::Entity;
use acacia_ecs::World;

use super::super::area;
use super::{fling, flush_pending, queue_stop};
use crate::components::UILayoutState;
use crate::ecs_dom::UIWorldViews;
use crate::mounted::MountedUIInstance;

/// Remember that a touch pan moved each box in `moved` by the pixels beside
/// it at `now`, and stop whatever motion the box was in before.
pub fn follow(world: &World, state: &mut MountedUIInstance, moved: &[(Entity, [f32; 2])], now: f64) {
    for &(node, took) in moved {
        let needs_snap = super::super::snap::snap_axes(&state.style(world, node)).is_some();
        let held = state.wheel_boxes.entry(node).or_default();
        if !held.panned {
            held.panned = true;
            held.recent.clear();
        }
        held.needs_snap = needs_snap;
        held.sample(now, took);
        queue_stop(state, node);
    }
}

/// Let go of every box a touch pan held: fling it on when the finger
/// `lifted` within [`FLING_WINDOW`](super::FLING_WINDOW) of the pan last
/// moving it, and leave it where it is otherwise.
pub fn release(world: &mut World, canvas: Entity, state: &mut MountedUIInstance, lifted: bool, now: f64) {
    let panned: Vec<Entity> = state
        .wheel_boxes
        .iter()
        .filter_map(|(&node, held)| held.panned.then_some(node))
        .collect();
    for node in panned {
        let area = {
            let views = UIWorldViews::new(world);
            area(state.scroll_view(&views), node)
        };
        let mut held = state.wheel_boxes.remove(&node).unwrap_or_default();
        held.panned = false;
        if lifted
            && let Some(area) = area
            && let Some(from) = world.get::<UILayoutState>(node).map(|layout| layout.scroll_offset())
        {
            fling(world, state, node, &area, &mut held, from, now);
        }
        held.recent.clear();
        if !held.idle() {
            state.wheel_boxes.insert(node, held);
        }
    }
    let _ = flush_pending(world, canvas, state);
}
