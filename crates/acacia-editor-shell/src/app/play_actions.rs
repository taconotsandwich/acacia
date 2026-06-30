use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::project::BuildCancelHandle;
use acacia_editor::service::EditorJobId;
use acacia_editor_runtime::RuntimePlayBackend;
use slint::ComponentHandle;

use crate::dock::bind::DockState;
#[cfg(feature = "editor-package-acacia-render")]
use crate::viewport::ViewportRenderer;
#[cfg(not(feature = "editor-package-acacia-render"))]
use crate::viewport_base::ViewportRenderer;
use crate::{EditorBridge, MainWindow};

use super::build_jobs::BuildScriptsCompletion;
use super::console::{push_console_error, push_console_info};
use super::game_view::{game_view_render_metrics_with_fallback, ViewportSurfaceMetrics};
use super::play_runtime::{
    enter_play, exit_play, play_error_requires_script_build, step_play_world,
};
use super::play_session::{play_can_step_one_state, set_play_session_state, PlaySessionState};
use super::script_build::start_build_scripts_job;
use super::viewport_surfaces::{
    game_view_size_from_surfaces, restore_viewport_authoring_surface, viewport_size_from_surfaces,
};
use super::{request_viewport_frames, VIEWPORT_SINGLE_FRAME_REQUEST};

pub(super) fn wire_play_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    project_root: &Rc<PathBuf>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    play_renderer: &Rc<RefCell<ViewportRenderer>>,
    dock: &Rc<RefCell<DockState>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    play_state: &Rc<RefCell<PlaySessionState>>,
    playing: &Rc<RefCell<bool>>,
    paused: &Rc<RefCell<bool>>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
    game_view_frame_requests: &Rc<RefCell<u8>>,
    active_build: &Rc<RefCell<Option<(EditorJobId, BuildCancelHandle)>>>,
    pending_play_after_build: &Rc<RefCell<Option<EditorJobId>>>,
    build_tx: &std::sync::mpsc::Sender<BuildScriptsCompletion>,
) {
    let bridge = window.global::<EditorBridge>();

    // Enter play mode: serialize the current authoring world (unsaved edits
    // included) and load it into the runtime backend. Bypasses `run_command`
    // (like the profiler callbacks) -- play is engine control, not an undoable
    // edit, and must not emit World hints that would fight the play display.
    bridge.on_enter_play({
        let host = Rc::clone(host);
        let backend = Rc::clone(play_backend);
        let play_state = Rc::clone(play_state);
        let playing = Rc::clone(playing);
        let paused = Rc::clone(paused);
        let renderer = Rc::clone(renderer);
        let play_renderer = Rc::clone(play_renderer);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        let game_view_frame_requests = Rc::clone(game_view_frame_requests);
        let project_root = Rc::clone(project_root);
        let active_build = Rc::clone(active_build);
        let build_tx = build_tx.clone();
        let pending_play_after_build = Rc::clone(pending_play_after_build);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let result = enter_play(
                &window,
                &host,
                &backend,
                &play_state,
                &playing,
                &paused,
                &renderer,
                &play_renderer,
                &viewport_frame_requests,
                &game_view_frame_requests,
                project_root.as_path(),
            );
            if let Err(err) = result {
                if play_error_requires_script_build(&err) {
                    let (build_result, job_id) =
                        start_build_scripts_job(&window, &host, &active_build, &build_tx);
                    if let Some(job_id) = job_id {
                        *pending_play_after_build.borrow_mut() = Some(job_id);
                        push_console_info(
                            &window,
                            &host,
                            "Play requires compiled scripts; running Build Scripts first."
                                .to_string(),
                            "play",
                        );
                    } else {
                        push_console_error(
                            &window,
                            &host,
                            format!(
                                "Play requires compiled scripts, but {}",
                                build_result.message
                            ),
                            "play",
                        );
                    }
                } else {
                    push_console_error(&window, &host, err, "play");
                }
            }
        }
    });

    // Exit play mode: tear the session down, return to edit mode, and restore the
    // authoring world in the viewport (the reflect loop re-enables now).
    bridge.on_exit_play({
        let host = Rc::clone(host);
        let backend = Rc::clone(play_backend);
        let play_state = Rc::clone(play_state);
        let playing = Rc::clone(playing);
        let paused = Rc::clone(paused);
        let renderer = Rc::clone(renderer);
        let play_renderer = Rc::clone(play_renderer);
        let dock = Rc::clone(dock);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        let game_view_frame_requests = Rc::clone(game_view_frame_requests);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if let Err(err) = exit_play(
                &window,
                &host,
                &backend,
                &play_state,
                &playing,
                &paused,
                &renderer,
                &play_renderer,
                &viewport_frame_requests,
                &game_view_frame_requests,
            ) {
                push_console_error(&window, &host, err, "play");
            } else {
                restore_viewport_authoring_surface(&window, &dock, &viewport_frame_requests);
            }
        }
    });

    // Toggle pause while play mode is active. A no-op in edit mode. The render
    // timer reads `paused` and stops stepping the runtime; the last Game View
    // frame stays on screen. No backend call -- the play backend has no pause
    // concept; not stepping IS pausing.
    bridge.on_pause_play({
        let play_state = Rc::clone(play_state);
        let playing = Rc::clone(playing);
        let paused = Rc::clone(paused);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let next = {
                let state = *play_state.borrow();
                if !state.can_toggle_pause() {
                    return;
                }
                state.toggled_pause().expect("toggleable state must toggle")
            };
            set_play_session_state(&window, &play_state, &playing, &paused, next);
        }
    });

    // Advance the paused runtime by exactly one fixed simulation frame. A no-op
    // unless play mode is paused. Runs one tick of the same `step_play_world`
    // body the render timer runs while playing, then applies the stepped
    // snapshot to both PlayMode views and requests a single frame so the next
    // timer tick presents exactly that one advanced frame.
    bridge.on_step_frame({
        let host = Rc::clone(host);
        let backend = Rc::clone(play_backend);
        let play_state = Rc::clone(play_state);
        let playing = Rc::clone(playing);
        let paused = Rc::clone(paused);
        let renderer = Rc::clone(renderer);
        let play_renderer = Rc::clone(play_renderer);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        let game_view_frame_requests = Rc::clone(game_view_frame_requests);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !play_can_step_one_state(*play_state.borrow()) {
                return;
            }
            set_play_session_state(
                &window,
                &play_state,
                &playing,
                &paused,
                PlaySessionState::Stepping,
            );
            let scale = window.window().scale_factor();
            let (world_w_log, world_h_log) = viewport_size_from_surfaces(&window);
            let (play_w_log, play_h_log) = game_view_size_from_surfaces(&window);
            let world_surface =
                ViewportSurfaceMetrics::from_logical(world_w_log, world_h_log, scale);
            let play_surface = ViewportSurfaceMetrics::from_logical(play_w_log, play_h_log, scale);
            let bridge = window.global::<EditorBridge>();
            let play_render_surface = game_view_render_metrics_with_fallback(
                play_surface,
                world_surface,
                bridge.get_game_view_profile_index(),
                scale,
            );

            // Advance one runtime frame. `step_play_world` drops play mode if the
            // session died.
            let (stepped_frame, step_error) = step_play_world(
                &window,
                &backend,
                &play_state,
                &playing,
                &paused,
                play_render_surface,
            );
            if let Some(err) = step_error {
                push_console_error(&window, &host, err, "play");
            }
            // Apply the stepped snapshot to both PlayMode views so the next
            // timer tick presents it without rebuilding either render world.
            if let Some(frame) = stepped_frame.as_ref() {
                {
                    let mut renderer = renderer.borrow_mut();
                    if let Err(err) =
                        renderer.apply_runtime_snapshot(&frame.live, &frame.ui_canvases)
                    {
                        push_console_error(
                            &window,
                            &host,
                            format!("step viewport snapshot apply failed: {err}"),
                            "play",
                        );
                    }
                }
                {
                    let mut play_renderer = play_renderer.borrow_mut();
                    if let Err(err) =
                        play_renderer.apply_runtime_snapshot(&frame.live, &frame.ui_canvases)
                    {
                        push_console_error(
                            &window,
                            &host,
                            format!("step game view snapshot apply failed: {err}"),
                            "play",
                        );
                    }
                }
            }
            if *play_state.borrow() == PlaySessionState::Stepping {
                set_play_session_state(
                    &window,
                    &play_state,
                    &playing,
                    &paused,
                    PlaySessionState::Paused,
                );
            }
            request_viewport_frames(&viewport_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
            request_viewport_frames(&game_view_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });
}
