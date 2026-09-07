use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::play::PlayError;
use acacia_editor::session::{EditorCommandResult, EditorSession, PlayFrame};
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

/// Force-clear the timeline scrub flag if it is still latched.
fn clear_timeline_scrub_flag(render: &RenderCoordinator) {
    render.clear_timeline_scrub();
}

/// A failed play action: the backend's own error kept as the variant it was
/// raised as, beside the cleanup failure a failed enter can leave behind.
///
/// Keeping the two apart is what lets the play flow route a refusal on its kind
/// (see [`play_error_requires_native_plugin_build`]) rather than on its wording.
/// Rendering it produces the same message the flattened string used to.
#[derive(Debug)]
pub(super) struct PlayActionError {
    error: PlayError,
    cleanup: Option<String>,
}

impl PlayActionError {
    /// The error the play backend reported, as the variant it reported.
    pub(super) fn play_error(&self) -> &PlayError {
        &self.error
    }
}

impl From<PlayError> for PlayActionError {
    fn from(error: PlayError) -> Self {
        Self {
            error,
            cleanup: None,
        }
    }
}

impl std::fmt::Display for PlayActionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.cleanup {
            Some(cleanup) => write!(
                formatter,
                "{}; enter-play cleanup failed: {cleanup}",
                self.error
            ),
            None => write!(formatter, "{}", self.error),
        }
    }
}

/// Enter play mode: serialize the current authoring world and load it into the
/// runtime backend, flipping the shared play flag and the toolbar button. Shared
/// by the Play button and the canonical live Game View play route.
pub(super) fn enter_play(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    session: &Rc<RefCell<EditorSession>>,
    render: &RenderCoordinator,
) -> Result<EditorCommandResult, PlayActionError> {
    if !session.borrow().play_session_state().can_enter() {
        return session
            .borrow_mut()
            .enter_play_mode()
            .map_err(PlayActionError::from);
    }
    // A scrub never survives the transition into play mode.
    clear_timeline_scrub_flag(render);
    let mut should_cleanup = false;
    let result: Result<EditorCommandResult, PlayError> = (|| {
        let scale = window.window().scale_factor();
        let (world_w_log, world_h_log) = viewport_size_from_surfaces(window, floating_windows);
        let (w_log, h_log) = game_view_size_from_surfaces(window, floating_windows);
        let fallback_surface =
            ViewportSurfaceMetrics::from_logical(world_w_log, world_h_log, scale);
        let visible_surface = ViewportSurfaceMetrics::from_logical(w_log, h_log, scale);
        let game_view = window.global::<GameViewContract>();
        let (width, height) = game_view_render_metrics_with_fallback(
            visible_surface,
            fallback_surface,
            game_view.get_game_view_profile_index(),
            scale,
        )
        .map(RenderBufferMetrics::size)
        .unwrap_or((1, 1));
        let (command, world) = {
            let mut session = session.borrow_mut();
            session
                .set_play_viewport_size(width, height)
                .map_err(PlayError::backend)?;
            // `enter_play_mode` may leave a backend active when its entry
            // lifecycle fails, so every attempted enter after backend setup
            // must run the normal exit cleanup on an error.
            should_cleanup = true;
            let command = session.enter_play_mode()?;
            let world = session
                .to_node_file()
                .map_err(|err| PlayError::backend(format!("play serialize failed: {err}")))?;
            (command, world)
        };
        sync_play_session_state(
            window,
            floating_windows,
            session.borrow().play_session_state(),
        );
        render.seed_play_world(&world).map_err(PlayError::backend)?;
        Ok(command)
    })();
    match result {
        Ok(command) => Ok(command),
        Err(error) => {
            let cleanup = should_cleanup
                .then(|| session.borrow_mut().exit_play_mode().err())
                .flatten();
            sync_play_session_state(
                window,
                floating_windows,
                session.borrow().play_session_state(),
            );
            Err(PlayActionError { error, cleanup })
        }
    }
}

/// Whether a failed enter is the play backend refusing a native plugin whose dev
/// dylib is absent, which the shell answers by offering that plugin's build.
///
/// The backend reports that refusal as its own variant, so the offer is made
/// for exactly the refusal it belongs to and no rewording can reach it. The
/// variant travels the same route in-process and from the play child, which
/// serializes it whole.
pub(super) fn play_error_requires_native_plugin_build(error: &PlayError) -> bool {
    matches!(
        error,
        PlayError::NativePluginNotBuilt { .. } | PlayError::NativeScriptsNotBuilt { .. }
    )
}

/// Exit play mode: tear the runtime session down, return to edit mode, and restore
/// the authoring world in the viewport. Shared by the Stop button and the live
/// canonical live Game View stop action.
pub(super) fn exit_play(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    session: &Rc<RefCell<EditorSession>>,
    render: &RenderCoordinator,
) -> Result<EditorCommandResult, String> {
    if !session.borrow().play_session_state().can_stop() {
        return session.borrow_mut().exit_play_mode();
    }
    let result = (|| {
        let command = session.borrow_mut().exit_play_mode()?;
        sync_play_session_state(
            window,
            floating_windows,
            session.borrow().play_session_state(),
        );
        // Drop any scrub latched before play started so the restore reflect below
        // and every later inspector-to-viewport reflect are not suppressed.
        clear_timeline_scrub_flag(render);
        let world = session
            .borrow()
            .to_node_file()
            .map_err(|err| format!("exit-play world restore failed: {err}"))?;
        render.restore_play_world(&world)?;
        Ok(command)
    })();
    match result {
        Ok(command) => Ok(command),
        Err(err) => {
            sync_play_session_state(
                window,
                floating_windows,
                session.borrow().play_session_state(),
            );
            Err(err)
        }
    }
}

#[cfg(test)]
#[path = "../tests/app/play_runtime/mod.rs"]
mod tests;
