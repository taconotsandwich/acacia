use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::session::{EditorCommandResult, EditorSession, PlayFrame};
use acacia_editor_host::play_runtime::PlayActionError;
use slint::ComponentHandle;

use crate::{GameViewContract, MainWindow};

use super::floating_windows::FloatingWindows;
use super::game_view_metrics::{
    game_view_render_metrics_with_fallback, RenderBufferMetrics, ViewportSurfaceMetrics,
};
use super::play_session::sync_play_session_state;
use super::viewport_surfaces::{game_view_size_from_surfaces, viewport_size_from_surfaces};
use super::RenderCoordinator;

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

pub(super) fn enter_play(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    session: &Rc<RefCell<EditorSession>>,
    render: &RenderCoordinator,
) -> Result<EditorCommandResult, PlayActionError> {
    if session.borrow().play_session_state().can_enter() {
        render.clear_timeline_scrub();
    }
    let scale = window.window().scale_factor();
    let (world_w_log, world_h_log) = viewport_size_from_surfaces(window, floating_windows);
    let (w_log, h_log) = game_view_size_from_surfaces(window, floating_windows);
    let fallback_surface = ViewportSurfaceMetrics::from_logical(world_w_log, world_h_log, scale);
    let visible_surface = ViewportSurfaceMetrics::from_logical(w_log, h_log, scale);
    let game_view = window.global::<GameViewContract>();
    let size = game_view_render_metrics_with_fallback(
        visible_surface,
        fallback_surface,
        game_view.get_game_view_profile_index(),
        scale,
    )
    .map(RenderBufferMetrics::size)
    .unwrap_or((1, 1));
    let result =
        acacia_editor_host::play_runtime::enter_play(&mut session.borrow_mut(), size, |world| {
            render.seed_play_world(world)
        });
    sync_play_session_state(
        window,
        floating_windows,
        session.borrow().play_session_state(),
    );
    result
}

pub(super) fn exit_play(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    session: &Rc<RefCell<EditorSession>>,
    render: &RenderCoordinator,
) -> Result<EditorCommandResult, String> {
    let result = acacia_editor_host::play_runtime::exit_play(
        &mut session.borrow_mut(),
        || render.clear_timeline_scrub(),
        |world| render.restore_play_world(world),
    );
    sync_play_session_state(
        window,
        floating_windows,
        session.borrow().play_session_state(),
    );
    result
}
