//! What a settled frame leaves for a frame nobody else asks for.
//!
//! An on-demand host draws only when something asks it to. Input, commands
//! and loads ask for themselves; what the UI moves on its own clock -- a CSS
//! animation or transition driven by `UIMotionPort`, a box gliding after the
//! wheel, a scrollbar easing to a new look -- asks here, once the frame's passes
//! have started, ticked and ended everything they will.

use std::time::Duration;

use acacia_app::{FrameDemand, Time};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::motion::UIMotionPort;
use acacia_ui_api::{UIActionModifiers, UIActionPayloadData, UIEventId, UIEventPhase};
use acacia_window::{WindowInputFrame, WindowInputFrames};

use crate::action_events::UIActionSource;
use crate::mounted::{MountedUIInstance, UIDocumentStore};

/// Step every canvas's scrollbars and caret to this frame, say which boxes
/// came to rest in it, and ask for the next frame while any canvas still has
/// something moving, or for a later one while something only waits to move.
pub fn ui_motion_frame_system(world: &mut World) {
    let mut moving = false;
    let mut due: Option<f64> = None;
    let mut active_clocks: Vec<Entity> = Vec::new();
    {
        let resources = world.resources();
        let time = resources.borrow::<Time>();
        let frames = resources.borrow::<WindowInputFrames>();
        let mut stream_queue = resources.borrow_mut::<acacia_events::EngineEventQueue>();
        let mut stream = stream_queue.as_deref_mut().map(crate::action_events::UIActionSink::new);
        if let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() {
            for (&canvas, state) in store.iter_mut() {
                let time_secs = super::clock_time_secs(time.as_deref(), state.clock);
                state.scroll_clock_secs = time_secs;
                // A window the platform has reported nothing for is in front.
                let window_focused = frames
                    .as_deref()
                    .and_then(|frames| frames.get(state.target_window))
                    .is_none_or(WindowInputFrame::focused);
                let smooth = super::scroll::wheel::tick_smooth(world, canvas, state, time_secs);
                let snapped = super::scroll::wheel::snap_idle(world, canvas, state);
                let window = state.target_window;
                for (node, delta) in smooth.into_iter().chain(snapped) {
                    super::push_scroll(
                        stream.as_mut(),
                        canvas,
                        state,
                        node,
                        window,
                        UIActionModifiers::EMPTY,
                        delta,
                    );
                }
                let caret = super::caret::step(state, window_focused, time_secs);
                if let Some(scale) = super::active_clock_scale(time.as_deref(), state.clock) {
                    let scale = f64::from(scale);
                    if let Some(next) = caret {
                        let wall_wait = next / scale;
                        due = Some(due.map_or(wall_wait, |due| due.min(wall_wait)));
                    }
                    moving |= still_moving(world, canvas, state, time_secs);
                    active_clocks.push(canvas);
                }
                for node in super::scroll::wheel::rest::settle(world, canvas, state) {
                    super::push_ui_event(
                        state,
                        stream.as_mut(),
                        canvas,
                        UIActionSource::new(state, node),
                        state.target_window,
                        UIEventId::Scroll.at(UIEventPhase::End),
                        UIActionModifiers::EMPTY,
                        UIActionPayloadData::None,
                    );
                }
            }
        }
    }
    if !moving
        && !active_clocks.is_empty()
        && let Some(host) = world
            .get_resource::<UIMotionPort>()
            .as_deref()
            .copied()
            .map(UIMotionPort::host)
    {
        for canvas in active_clocks {
            if host.has_moving_tracks(world, canvas) {
                moving = true;
                break;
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

/// Whether a later frame writes something new on `state` from UI scroll tweens.
pub(crate) fn still_moving(world: &World, canvas: Entity, state: &MountedUIInstance, time_secs: f64) -> bool {
    super::scroll::wheel::moving(world, canvas, state, time_secs)
}
