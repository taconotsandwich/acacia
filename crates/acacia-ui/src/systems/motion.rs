//! What a settled frame leaves for a frame nobody else asks for.
//!
//! An on-demand host draws only when something asks it to. Input, commands
//! and loads ask for themselves; what the UI moves on its own clock -- a CSS
//! animation, a transition, a box gliding after the wheel -- asks here, once
//! the frame's passes have started, ticked and ended everything they will.

use acacia_app::{FrameDemand, Time};
use acacia_ecs::World;

use crate::mounted::{MountedUiInstance, UiDocumentStore};

/// Ask for the next frame while any canvas still has something moving.
pub fn ui_motion_frame_system(world: &mut World) {
    let time_secs = world
        .get_resource::<Time>()
        .map_or(0.0, |time| time.total_secs());
    let moving = world
        .get_resource::<UiDocumentStore>()
        .is_some_and(|store| {
            store
                .iter()
                .any(|(_, state)| still_moving(state, time_secs))
        });
    if moving {
        if let Some(demand) = world.get_resource::<FrameDemand>() {
            demand.request_frame();
        }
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
