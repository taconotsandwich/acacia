use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::session::{EditorSession, PlayFrame};

use crate::MainWindow;

use super::floating_windows::FloatingWindows;
use super::game_view_metrics::RenderBufferMetrics;
use super::play_session::sync_play_session_state;

/// Advance the running play backend by exactly one fixed simulation frame,
/// returning the live runtime snapshot to apply to Game View
/// (`None` when nothing stepped) and any error.
///
/// This is the single-tick body the render timer runs each tick while play mode
/// is running (and not paused), and the Step button runs once while paused -- so
/// stepping is identical whether driven by the clock or by hand. The play backend
/// has no pause concept (see the backend's `step`): not calling this IS
/// pausing. If the runtime session died mid-step, play mode is dropped here
/// (playing + paused reset, surfaces synced) so callers fall back to edit mode.
pub(super) fn step_play_world(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    session: &Rc<RefCell<EditorSession>>,
    play_render_surface: Option<RenderBufferMetrics>,
) -> (Option<PlayFrame>, Option<String>) {
    let viewport_size = play_render_surface.map(RenderBufferMetrics::size);
    let stepped = session.borrow_mut().step_play_frame(1, viewport_size);
    let state = session.borrow().play_session_state();
    sync_play_session_state(window, floating_windows, state);
    match stepped {
        Ok((_, frame)) => (Some(frame), None),
        Err(error) => (None, Some(format!("play stopped: {error}"))),
    }
}
