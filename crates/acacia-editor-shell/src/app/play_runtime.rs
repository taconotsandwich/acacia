use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::session::{EditorCommandResult, EditorSession, PlayFrame};
use slint::ComponentHandle;

use crate::{GameViewContract, MainWindow};

use super::floating_windows::FloatingWindows;
use super::game_view::{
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
/// has no pause concept (see `RuntimePlayBackend::step`): not calling this IS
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

/// Enter play mode: serialize the current authoring world and load it into the
/// runtime backend, flipping the shared play flag and the toolbar button. Shared
/// by the Play button and the canonical live Game View play route.
pub(super) fn enter_play(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    session: &Rc<RefCell<EditorSession>>,
    render: &RenderCoordinator,
) -> Result<EditorCommandResult, String> {
    if !session.borrow().play_session_state().can_enter() {
        return session.borrow_mut().enter_play_mode();
    }
    // A scrub never survives the transition into play mode.
    clear_timeline_scrub_flag(render);
    let mut should_cleanup = false;
    let result = (|| {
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
            session.set_play_viewport_size(width, height)?;
            // `enter_play_mode` may leave a backend active when its entry
            // lifecycle fails, so every attempted enter after backend setup
            // must run the normal exit cleanup on an error.
            should_cleanup = true;
            let command = session.enter_play_mode()?;
            let world = session
                .to_node_file()
                .map_err(|err| format!("play serialize failed: {err}"))?;
            (command, world)
        };
        sync_play_session_state(
            window,
            floating_windows,
            session.borrow().play_session_state(),
        );
        render.seed_play_world(&world)?;
        Ok(command)
    })();
    match result {
        Ok(command) => Ok(command),
        Err(err) => {
            let cleanup = should_cleanup
                .then(|| session.borrow_mut().exit_play_mode().err())
                .flatten();
            sync_play_session_state(
                window,
                floating_windows,
                session.borrow().play_session_state(),
            );
            Err(match cleanup {
                Some(cleanup) => format!("{err}; enter-play cleanup failed: {cleanup}"),
                None => err,
            })
        }
    }
}

pub(super) fn play_error_requires_script_build(message: &str) -> bool {
    message.contains("compiled scripts are not available")
        || message.contains("run Build Scripts before entering play")
        || message.contains("managed play enter did not return an instance")
        || message.contains("failed to attach")
}

/// Whether a failed enter is the play backend refusing a native plugin whose dev
/// dylib is absent. The backend's refusal is the only signal the shell gets, so
/// this keys on the phrase that message is built around; changing it there
/// silently disables the recovery here.
pub(super) fn play_error_requires_native_plugin_build(message: &str) -> bool {
    message.contains("has no compiled dylib at")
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
mod tests {
    use super::*;

    /// The two enter-play refusals the shell can recover from must be told apart
    /// by their real wording, and each must route to exactly one recovery.
    ///
    /// The native message is produced by
    /// `acacia-editor-runtime/src/full/native_play.rs`, which pins the same
    /// phrase from its own side; this replica is built with that format string so
    /// a reworded refusal shows up here rather than as a silently dead offer.
    #[test]
    fn enter_play_refusals_route_to_their_own_recovery() {
        let unbuilt_plugin = format!(
            "native plugin '{name}' has no compiled dylib at {dylib}; build it with `cargo build` in {crate_dir} before entering play",
            name = "ghost",
            dylib = "/game/plugins/ghost/target/debug/libghost.dylib",
            crate_dir = "/game/plugins/ghost",
        );
        let unbuilt_scripts = format!(
            "world contains authored scripts but compiled scripts are not available at {}; run Build Scripts before entering play",
            "/game/build/editor/debug/scripts"
        );

        assert!(play_error_requires_native_plugin_build(&unbuilt_plugin));
        assert!(!play_error_requires_script_build(&unbuilt_plugin));

        assert!(play_error_requires_script_build(&unbuilt_scripts));
        assert!(!play_error_requires_native_plugin_build(&unbuilt_scripts));

        let unrelated = "load native plugin 'ghost' from /game/plugins/ghost: \
             invalid ABI version 3";
        assert!(!play_error_requires_native_plugin_build(unrelated));
        assert!(!play_error_requires_script_build(unrelated));
    }
}
