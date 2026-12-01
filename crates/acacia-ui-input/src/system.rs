use acacia_ui_api::UiPointerId;

use super::routing::route_window;
use super::*;

/// Route this frame's input into the canvases it belongs to.
///
/// Every window is routed on its own facts: its own pointers, at its own
/// display scale, through the canvases mounted on it. Nothing a window reports
/// is ever offered to a canvas on another window, so the reach of a pointer is
/// bounded by the window it arrived on rather than by a check each canvas
/// remembers to make.
pub fn ui_input_system(world: &mut World) {
    acacia_ui_mount::systems::selection_actions::flush_world(world);
    // A host assembled without the UI plugin -- a test world, an adapter that
    // mounts a store by hand -- still routes pointers, and a pointer routed is
    // a pointer that can be captured, so the book it is captured in is the
    // router's to open.
    if world.get_resource::<UiPointerCapture>().is_none() {
        world.insert_resource(UiPointerCapture::new());
    }
    capture::release_stale(world);
    // A modal scope that has appeared takes focus, and one that has gone away
    // gives it back. That happens whether or not a window reported anything, so
    // it is settled before the frame's input is routed rather than inside it.
    focus::settle::settle(world);
    let frame_context = ui_frame_context(world);
    let order = acacia_ui_mount::systems::mount::routing_order(world);
    let mut answers: Vec<WindowAnswer> = Vec::new();
    {
        let time = world.get_resource::<acacia_app::Time>();
        for (window, canvases) in &order {
            if let Some(answer) = route_window(world, &frame_context, *window, canvases, time.as_deref()) {
                answers.push(answer);
            }
        }
    }

    drop(frame_context);

    // Focus belongs to the window rather than to a canvas, and a canvas takes
    // it from a press or from a scope that appeared -- neither of which asked
    // the window's other canvases to let go. Settling it here rather than
    // inside the routing pass reaches a window that reported nothing at all.
    let took: Vec<(WindowId, acacia_core::Entity)> = answers
        .iter()
        .filter_map(|answer| Some((answer.window, answer.focus_took?)))
        .collect();
    focus::settle::settle_owners(world, &order, &took);

    let still_held: Vec<(WindowId, &[UiPointerId])> = answers
        .iter()
        .map(|answer| (answer.window, answer.held.as_slice()))
        .collect();
    capture::release_spent(world, &still_held);

    // Content that moved under a pointer after the frame read what it is over
    // may stay there while the pointer never moves again, so the next frame
    // reads what that pointer is over now.
    if answers.iter().any(|answer| answer.hover_stale)
        && let Some(demand) = world.get_resource::<acacia_app::FrameDemand>()
    {
        demand.request_frame();
    }

    for answer in answers {
        text_edit::sync_window_text_input(world, answer.window, answer.any_focused_input, answer.candidate_area);
        window::sync_window_cursor(world, answer.window, &answer.cursor);
    }
    request_tooltip_frame(world, world.get_resource::<acacia_app::Time>().as_deref());
    acacia_ui_mount::systems::selection_actions::flush_world(world);
}

/// Ask for the frame the earliest waiting tooltip opens on.
fn request_tooltip_frame(world: &World, time: Option<&acacia_app::Time>) {
    let wait = world.get_resource::<UiDocumentStore>().and_then(|store| {
        store
            .iter()
            .filter_map(|(_, state)| {
                let scale = acacia_ui_mount::systems::active_clock_scale(time, state.clock)?;
                let now = acacia_ui_mount::systems::clock_time_secs(time, state.clock);
                popup::tooltip_wait(state, now).map(|delay| delay / f64::from(scale))
            })
            .reduce(f64::min)
    });
    let Some(wait) = wait.and_then(|wait| std::time::Duration::try_from_secs_f64(wait).ok()) else {
        return;
    };
    if let Some(demand) = world.get_resource::<acacia_app::FrameDemand>() {
        demand.request_frame_after(wait);
    }
}

/// What one window's routing pass leaves for that window to be told.
pub(super) struct WindowAnswer {
    /// The window this answers for.
    pub(super) window: WindowId,
    /// The pointers the window still reports holding a button, which are the
    /// only ones whose captures outlive this frame.
    pub(super) held: Vec<UiPointerId>,
    /// Whether any canvas on it ends the frame with a focused text input.
    /// Drives the window's text-input (IME) enable state.
    pub(super) any_focused_input: bool,
    /// Where that field paints its caret, which is where the platform stands
    /// the candidate window an input method composes in.
    pub(super) candidate_area: Option<acacia_core::Rect>,
    /// The shape or picture the window's pointer takes, from the element the
    /// pointer is bound to on the topmost canvas that had it.
    pub(super) cursor: window::UiWindowCursor,
    /// The canvas a press on it moved focus onto, which is the one that keeps
    /// the window's focus when the frame is settled.
    pub(super) focus_took: Option<acacia_core::Entity>,
    /// Whether content on it moved under a pointer after the frame read what
    /// the pointer is over.
    pub(super) hover_stale: bool,
}
