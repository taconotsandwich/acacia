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
//! every frame until then. The focused field's caret blinks the same way: it
//! asks for the frame it next shows or hides on, and for nothing while there
//! is no caret to blink.
//!
//! A box that scrolled says here that it came to rest, once every pass that
//! could move it this frame has run: the frame its glide or fling ends, the
//! frame the finger or the bar that held it lets go, or the frame it jumped
//! when nothing holds it.

use std::time::Duration;

use acacia_app::{FrameDemand, Time};
use acacia_ecs::World;
use acacia_ui_api::{UiActionModifiers, UiActionPayloadData, UiEventId, UiEventPhase};
use acacia_window::{WindowInputFrame, WindowInputFrames};

use crate::action_events::UiActionSource;
use crate::mounted::{MountedUiInstance, UiDocumentStore};

/// Step every canvas's scrollbars and caret to this frame, say which boxes
/// came to rest in it, and ask for the next frame while any canvas still has
/// something moving, or for a later one while something only waits to move.
pub fn ui_motion_frame_system(world: &mut World) {
    let mut moving = false;
    let mut due: Option<f64> = None;
    {
        let resources = world.resources();
        let time = resources.borrow::<Time>();
        let frames = resources.borrow::<WindowInputFrames>();
        let mut stream_queue = resources.borrow_mut::<acacia_events::EngineEventQueue>();
        let mut stream = stream_queue.as_deref_mut().map(crate::action_events::UiActionSink::new);
        if let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() {
            for (&canvas, state) in store.iter_mut() {
                let time_secs = super::clock_time_secs(time.as_deref(), state.clock);
                // A window the platform has reported nothing for is in front.
                let window_focused = frames
                    .as_deref()
                    .and_then(|frames| frames.get(state.target_window))
                    .is_none_or(WindowInputFrame::focused);
                let bar = super::scroll::bar::step(state, time_secs);
                let caret = super::caret::step(state, window_focused, time_secs);
                if let Some(scale) = super::active_clock_scale(time.as_deref(), state.clock) {
                    let scale = f64::from(scale);
                    for next in [bar, caret].into_iter().flatten() {
                        let wall_wait = next / scale;
                        due = Some(due.map_or(wall_wait, |due| due.min(wall_wait)));
                    }
                    moving |= still_moving(state, time_secs);
                }
                for node in super::scroll::wheel::rest::settle(state) {
                    super::push_ui_event(
                        stream.as_mut(),
                        canvas,
                        UiActionSource::new(state, node),
                        state.target_window,
                        UiEventId::Scroll.at(UiEventPhase::End),
                        UiActionModifiers::EMPTY,
                        UiActionPayloadData::None,
                    );
                }
            }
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
    state.transitions.values().any(|running| !running.is_empty())
        || state
            .animations
            .values()
            .flatten()
            .any(|animation| animation.moving(time_secs))
        || super::scroll::wheel::moving(state, time_secs)
}
