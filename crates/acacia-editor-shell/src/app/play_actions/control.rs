use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor_runtime::RuntimePlayBackend;
use slint::ComponentHandle;

use crate::viewport_contract::ViewportRenderer;
use crate::{EditorBridge, MainWindow};

use super::super::console::push_console_error;
use super::super::game_view::{game_view_render_metrics_with_fallback, ViewportSurfaceMetrics};
use super::super::play_runtime::step_play_world;
use super::super::play_session::{
    play_can_step_one_state, set_play_session_state, PlaySessionState,
};
use super::super::viewport_surfaces::{game_view_size_from_surfaces, viewport_size_from_surfaces};
use super::super::{request_viewport_frames, VIEWPORT_SINGLE_FRAME_REQUEST};

pub(super) fn wire_play_control_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    play_renderer: &Rc<RefCell<ViewportRenderer>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    play_state: &Rc<RefCell<PlaySessionState>>,
    playing: &Rc<RefCell<bool>>,
    paused: &Rc<RefCell<bool>>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
    game_view_frame_requests: &Rc<RefCell<u8>>,
) {
    let actions = window.global::<crate::EditorActions>();

    actions.on_pause_play({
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

    actions.on_step_frame({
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
