//! What a settled frame leaves for a frame nobody else asks for.
//!
//! An on-demand host draws only when something asks it to. Input, commands
//! and loads ask for themselves; what the UI moves on its own clock -- a CSS
//! animation, a transition, a box gliding after the wheel, a scrollbar easing
//! to a new look -- asks here, once the frame's passes have started, ticked
//! and ended everything they will.
//!
//! A scrollbar is stepped here too, because what it eases toward is read from
//! the frame's input and layout, which have both run by now. One that is only
//! waiting out a delay asks for the frame its delay ends on rather than for
//! every frame until then.

use std::time::Duration;

use acacia_app::{FrameDemand, Time};
use acacia_ecs::World;

use crate::mounted::{MountedUiInstance, UiDocumentStore};

/// Step every canvas's scrollbars to this frame, and ask for the next frame
/// while any canvas still has something moving, or for a later one while
/// something only waits to move.
pub fn ui_motion_frame_system(world: &mut World) {
    let time_secs = world
        .get_resource::<Time>()
        .map_or(0.0, |time| time.total_secs());
    let mut moving = false;
    let mut due: Option<f64> = None;
    if let Some(store) = world.get_resource_mut::<UiDocumentStore>() {
        for (_, state) in store.iter_mut() {
            if let Some(next) = super::scroll::bar::step(state, time_secs) {
                due = Some(due.map_or(next, |due| due.min(next)));
            }
            moving |= still_moving(state, time_secs);
        }
    }
    let Some(demand) = world.get_resource::<FrameDemand>() else {
        return;
    };
    match due {
        _ if moving => demand.request_frame(),
        Some(wait) => demand.request_frame_after(Duration::from_secs_f64(wait)),
        None => {}
    }
}

/// Whether a later frame writes something new on `state`: a transition has
/// not reached its end, an animation is running or waiting out its delay, or a
/// box is still gliding or flung.
/// The frame an animation stops on is the one after its last moving frame, so
/// asking while it moves is what gets its final value painted.
pub(crate) fn still_moving(state: &MountedUiInstance, time_secs: f64) -> bool {
    state
        .transitions
        .values()
        .any(|running| !running.is_empty())
        || state
            .animations
            .values()
            .flatten()
            .any(|animation| animation.moving(time_secs))
        || super::scroll::wheel::moving(state, time_secs)
}
