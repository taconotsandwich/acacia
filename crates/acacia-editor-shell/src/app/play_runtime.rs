use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::play::PlayModeBackend;
use acacia_editor_runtime::{RuntimePlayBackend, RuntimeUiCanvasSnapshot};
use acacia_node::NodeFile;
use slint::ComponentHandle;

use crate::viewport_contract::ViewportRenderer;
use crate::{EditorBridge, MainWindow};

use super::game_view::{
    game_view_render_metrics_with_fallback, RenderBufferMetrics, ViewportSurfaceMetrics,
};
use super::play_session::{
    play_cleanup_failure, play_failure_state, set_play_session_state, PlaySessionState,
};
use super::viewport_surfaces::{game_view_size_from_surfaces, viewport_size_from_surfaces};
use super::{
    request_viewport_frames, REFLECT, VIEWPORT_SETTLE_FRAME_REQUESTS, VIEWPORT_SINGLE_FRAME_REQUEST,
};

pub(super) struct LivePlayFrame {
    pub(super) live: NodeFile,
    pub(super) ui_canvases: Vec<RuntimeUiCanvasSnapshot>,
}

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
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    play_state: &Rc<RefCell<PlaySessionState>>,
    playing: &Rc<RefCell<bool>>,
    paused: &Rc<RefCell<bool>>,
    play_render_surface: Option<RenderBufferMetrics>,
) -> (Option<LivePlayFrame>, Option<String>) {
    let mut error: Option<String> = None;
    let mut live_frame: Option<LivePlayFrame> = None;
    {
        let mut backend = play_backend.borrow_mut();
        if backend.is_active() {
            if let Some((w, h)) = play_render_surface.map(RenderBufferMetrics::size) {
                if let Err(err) = backend.set_viewport_size(w, h) {
                    error = Some(format!("game view resize failed: {err}"));
                }
            }
            let stepped = backend.step(1).and_then(|_| {
                let live = backend.snapshot()?;
                let ui_canvases = backend.ui_canvas_snapshots()?;
                Ok(LivePlayFrame { live, ui_canvases })
            });
            match stepped {
                Ok(frame) => {
                    live_frame = Some(frame);
                }
                Err(err) => {
                    error = Some(format!("play stopped: {err}"));
                }
            }
        }
        let backend_active = backend.is_active();
        let next_state = if !backend_active {
            Some(PlaySessionState::Stopped)
        } else if error.is_some() {
            Some(PlaySessionState::Stopping)
        } else {
            None
        };
        drop(backend);
        if let Some(next_state) = next_state {
            set_play_session_state(window, play_state, playing, paused, next_state);
        }
    }
    (live_frame, error)
}

/// Force-clear the timeline scrub flag if it is still latched.
fn clear_timeline_scrub_flag() {
    REFLECT.with(|cell| {
        if let Some(handles) = cell.borrow().as_ref() {
            *handles.scrubbing.borrow_mut() = false;
        }
    });
}

/// Enter play mode: serialize the current authoring world and load it into the
/// runtime backend, flipping the shared play flag and the toolbar button. Shared
/// by the Play button and the live `Acacia.Editor.GameView.Play` route.
pub(super) fn enter_play(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    play_state: &Rc<RefCell<PlaySessionState>>,
    playing: &Rc<RefCell<bool>>,
    paused: &Rc<RefCell<bool>>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    play_renderer: &Rc<RefCell<ViewportRenderer>>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
    game_view_frame_requests: &Rc<RefCell<u8>>,
    project_root: &Path,
) -> Result<(), String> {
    if !play_state.borrow().can_enter() {
        return Err("play session is already active".to_string());
    }
    // A scrub never survives the transition into play mode.
    clear_timeline_scrub_flag();
    set_play_session_state(
        window,
        play_state,
        playing,
        paused,
        PlaySessionState::Starting,
    );
    let result = (|| {
        let world = host
            .borrow()
            .service()
            .to_node_file()
            .map_err(|err| format!("play serialize failed: {err}"))?;
        let scale = window.window().scale_factor();
        let (world_w_log, world_h_log) = viewport_size_from_surfaces(window);
        let (w_log, h_log) = game_view_size_from_surfaces(window);
        let fallback_surface =
            ViewportSurfaceMetrics::from_logical(world_w_log, world_h_log, scale);
        let visible_surface = ViewportSurfaceMetrics::from_logical(w_log, h_log, scale);
        let bridge = window.global::<EditorBridge>();
        let (width, height) = game_view_render_metrics_with_fallback(
            visible_surface,
            fallback_surface,
            bridge.get_game_view_profile_index(),
            scale,
        )
        .map(RenderBufferMetrics::size)
        .unwrap_or((1, 1));
        {
            let mut backend = play_backend.borrow_mut();
            backend
                .set_viewport_size(width, height)
                .and_then(|_| backend.enter(&world, project_root))
                .map_err(|err| format!("enter play failed: {err}"))?;
        }
        renderer
            .borrow_mut()
            .reload_world(&world)
            .map_err(|err| format!("enter-play viewport seed failed: {err}"))?;
        play_renderer
            .borrow_mut()
            .reload_runtime_world(&world)
            .map_err(|err| format!("enter-play game view seed failed: {err}"))?;
        request_viewport_frames(viewport_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        request_viewport_frames(game_view_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        Ok(())
    })();
    match result {
        Ok(()) => {
            set_play_session_state(
                window,
                play_state,
                playing,
                paused,
                PlaySessionState::Playing,
            );
            Ok(())
        }
        Err(err) => {
            let (cleanup_error, backend_active) = {
                let mut backend = play_backend.borrow_mut();
                let cleanup_error = backend
                    .exit()
                    .err()
                    .map(|cleanup_error| cleanup_error.to_string());
                (cleanup_error, backend.is_active())
            };
            let err = match play_cleanup_failure("enter-play", cleanup_error, backend_active) {
                Some(cleanup_failure) => format!("{err}; {cleanup_failure}"),
                None => err,
            };
            set_play_session_state(
                window,
                play_state,
                playing,
                paused,
                play_failure_state(backend_active),
            );
            Err(err)
        }
    }
}

pub(super) fn play_error_requires_script_build(message: &str) -> bool {
    message.contains("compiled scripts are not available")
        || message.contains("run Build Scripts before entering play")
        || message.contains("managed play enter did not return an instance")
        || message.contains("failed to attach")
}

/// Exit play mode: tear the runtime session down, return to edit mode, and restore
/// the authoring world in the viewport. Shared by the Stop button and the live
/// `Acacia.Editor.GameView.Play` stop action.
pub(super) fn exit_play(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    play_state: &Rc<RefCell<PlaySessionState>>,
    playing: &Rc<RefCell<bool>>,
    paused: &Rc<RefCell<bool>>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    play_renderer: &Rc<RefCell<ViewportRenderer>>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
    game_view_frame_requests: &Rc<RefCell<u8>>,
) -> Result<(), String> {
    if !play_state.borrow().can_stop() {
        return Ok(());
    }
    set_play_session_state(
        window,
        play_state,
        playing,
        paused,
        PlaySessionState::Stopping,
    );
    let result = (|| {
        {
            let mut backend = play_backend.borrow_mut();
            let cleanup_error = backend
                .exit()
                .err()
                .map(|cleanup_error| cleanup_error.to_string());
            if let Some(cleanup_failure) =
                play_cleanup_failure("exit-play", cleanup_error, backend.is_active())
            {
                return Err(cleanup_failure);
            }
        }
        // Drop any scrub latched before play started so the restore reflect below
        // and every later inspector-to-viewport reflect are not suppressed.
        clear_timeline_scrub_flag();
        let world = host
            .borrow()
            .service()
            .to_node_file()
            .map_err(|err| format!("exit-play world restore failed: {err}"))?;
        renderer
            .borrow_mut()
            .reload_world(&world)
            .map_err(|err| format!("exit-play reload failed: {err}"))?;
        play_renderer
            .borrow_mut()
            .reload_runtime_world(&world)
            .map_err(|err| format!("exit-play game view reload failed: {err}"))?;
        request_viewport_frames(viewport_frame_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        request_viewport_frames(game_view_frame_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        Ok(())
    })();
    match result {
        Ok(()) => {
            set_play_session_state(
                window,
                play_state,
                playing,
                paused,
                PlaySessionState::Stopped,
            );
            Ok(())
        }
        Err(err) => {
            let backend_active = play_backend.borrow().is_active();
            set_play_session_state(
                window,
                play_state,
                playing,
                paused,
                play_failure_state(backend_active),
            );
            Err(err)
        }
    }
}
