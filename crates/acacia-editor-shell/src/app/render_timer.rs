use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use acacia_console::LogCollectorReceiver;
use acacia_editor::host::EditorHost;
use acacia_editor::project::BuildCancelHandle;
use acacia_editor::service::EditorJobId;
use acacia_editor_runtime::RuntimePlayBackend;
use glam::Vec3;
use slint::ComponentHandle;

use crate::dock::bind::DockState;
#[cfg(feature = "editor-package-acacia-render")]
use crate::viewport::ViewportRenderer;
#[cfg(not(feature = "editor-package-acacia-render"))]
use crate::viewport_base::ViewportRenderer;
use crate::{EditorBridge, MainWindow};

use super::app_state::ProfilerUiState;
use super::build_jobs::{
    drain_platform_build_messages, drain_script_build_completions, BuildScriptsCompletion,
    PlatformBuildDrain, PlatformBuildMessage, ScriptBuildDrain,
};
use super::console::{log_entry_to_console, push_console_error, sync_console};
use super::game_view::{
    game_view_render_metrics, game_view_render_metrics_with_fallback, viewport_render_metrics,
    ViewportSurfaceMetrics,
};
use super::play_runtime::{step_play_world, LivePlayFrame};
use super::play_session::{
    play_should_step_state, viewport_should_consume_play_snapshot, PlaySessionState,
};
use super::surface_sync::{sync_game_view_camera_status_surfaces, sync_profiler_surfaces};
use super::viewport_input::ViewportInput;
use super::viewport_preview::{
    sync_asset_preview, sync_authoring_viewport_preview, ViewportPreviewKey,
};
use super::viewport_startup::viewport_needs_startup_render;
use super::viewport_surfaces::{
    asset_preview_size_from_surfaces, game_view_size_from_surfaces,
    sync_asset_preview_frame_surfaces, sync_game_view_frame_surfaces, sync_viewport_frame_surfaces,
    sync_viewport_view_mode, viewport_size_from_surfaces,
};
use super::{
    editor_surface_can_poll_pending_readback, editor_surface_should_render,
    request_viewport_frames, EDITOR_VIEWPORT_FRAME_INTERVAL_MS, VIEWPORT_SETTLE_FRAME_REQUESTS,
    VIEWPORT_SINGLE_FRAME_REQUEST,
};

pub(super) fn start_viewport_timer(
    window: &MainWindow,
    log_rx: LogCollectorReceiver,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    asset_preview_renderer: &Rc<RefCell<ViewportRenderer>>,
    play_renderer: &Rc<RefCell<ViewportRenderer>>,
    dock: &Rc<RefCell<DockState>>,
    input: &Rc<RefCell<ViewportInput>>,
    profiler_ui: &Rc<RefCell<ProfilerUiState>>,
    play_state: &Rc<RefCell<PlaySessionState>>,
    playing: &Rc<RefCell<bool>>,
    paused: &Rc<RefCell<bool>>,
    scrubbing: &Rc<RefCell<bool>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    host: &Rc<RefCell<EditorHost>>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
    asset_preview_frame_requests: &Rc<RefCell<u8>>,
    game_view_frame_requests: &Rc<RefCell<u8>>,
    active_viewport_preview_key: &Rc<RefCell<Option<ViewportPreviewKey>>>,
    active_asset_preview_key: &Rc<RefCell<Option<ViewportPreviewKey>>>,
    active_build: &Rc<RefCell<Option<(EditorJobId, BuildCancelHandle)>>>,
    pending_play_after_build: &Rc<RefCell<Option<EditorJobId>>>,
    project_root: &Rc<PathBuf>,
    build_rx: std::sync::mpsc::Receiver<BuildScriptsCompletion>,
    platform_build_rx: std::sync::mpsc::Receiver<PlatformBuildMessage>,
) -> slint::Timer {
    let weak = window.as_weak();
    let viewport_timer = slint::Timer::default();
    let mut last_tick = Instant::now();
    viewport_timer.start(
    slint::TimerMode::Repeated,
    Duration::from_millis(EDITOR_VIEWPORT_FRAME_INTERVAL_MS),
    {
        let renderer = Rc::clone(&renderer);
        let asset_preview_renderer = Rc::clone(&asset_preview_renderer);
        let play_renderer = Rc::clone(&play_renderer);
        let dock = Rc::clone(&dock);
        let input = Rc::clone(&input);
        let profiler_ui = Rc::clone(&profiler_ui);
        let play_state = Rc::clone(&play_state);
        let playing = Rc::clone(&playing);
        let paused = Rc::clone(&paused);
        let scrubbing = Rc::clone(&scrubbing);
        let play_backend = Rc::clone(&play_backend);
        let host = Rc::clone(&host);
        let viewport_frame_requests = Rc::clone(&viewport_frame_requests);
        let asset_preview_frame_requests = Rc::clone(&asset_preview_frame_requests);
        let game_view_frame_requests = Rc::clone(&game_view_frame_requests);
        let active_viewport_preview_key = Rc::clone(&active_viewport_preview_key);
        let active_asset_preview_key = Rc::clone(&active_asset_preview_key);
        let active_build = Rc::clone(&active_build);
        let pending_play_after_build = Rc::clone(&pending_play_after_build);
        let timer_project_root = Rc::clone(&project_root);
        // Moved (not cloned): this timer is the sole drain of the build channels.
        let build_rx = build_rx;
        let platform_build_rx = platform_build_rx;
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };

            let now = Instant::now();
            let dt = now.duration_since(last_tick).as_secs_f32();
            last_tick = now;

            // Drive the engine only when a visible surface needs it. Hidden
            // tab-stack panels stay mounted in the dock model but should not
            // keep the preview world rendering while the editor is idle.
            let (viewport_visible, asset_preview_visible, game_view_visible, profiler_visible) = {
                let dock = dock.borrow();
                (
                    dock.is_viewport_visible(),
                    dock.is_asset_preview_visible(),
                    dock.is_game_view_visible(),
                    dock.is_profiler_visible(),
                )
            };
            let profiler_drives_render = {
                let ui = profiler_ui.borrow();
                profiler_visible && ui.enabled && ui.follow_live
            };
            let mut play_state_now = *play_state.borrow();
            let mut playing_now = play_state_now.is_active();
            // While paused, play mode is still active but the simulation is
            // held: we don't step and we don't drive the viewports
            // continuously (the last frame stays put). A Step request bumps the
            // frame-request counters to present a single advanced frame.
            let stepping = play_should_step_state(play_state_now);
            let fly_dir = input.borrow().fly_dir();
            let camera_flying = viewport_visible && fly_dir != Vec3::ZERO;
            let world_content_pending = viewport_visible
                && viewport_needs_startup_render(&renderer.borrow().debug_stats());
            let asset_preview_content_pending = asset_preview_visible
                && viewport_needs_startup_render(&asset_preview_renderer.borrow().debug_stats());
            let play_content_pending = game_view_visible
                && viewport_needs_startup_render(&play_renderer.borrow().debug_stats());
            let drive_world_continuously =
                profiler_drives_render || camera_flying || world_content_pending;
            let drive_asset_preview_continuously = asset_preview_content_pending;
            let drive_play_continuously =
                (stepping && game_view_visible) || play_content_pending;

            let scale = window.window().scale_factor();
            let (world_w_log, world_h_log) = viewport_size_from_surfaces(&window);
            let (asset_w_log, asset_h_log) = asset_preview_size_from_surfaces(&window);
            let (play_w_log, play_h_log) = game_view_size_from_surfaces(&window);
            let world_surface =
                ViewportSurfaceMetrics::from_logical(world_w_log, world_h_log, scale);
            let asset_surface =
                ViewportSurfaceMetrics::from_logical(asset_w_log, asset_h_log, scale);
            let play_surface =
                ViewportSurfaceMetrics::from_logical(play_w_log, play_h_log, scale);
            let bridge = window.global::<EditorBridge>();
            let game_view_profile_index = bridge.get_game_view_profile_index();
            let play_render_surface =
                game_view_render_metrics(play_surface, game_view_profile_index, scale);
            let shared_game_view_render_surface = game_view_render_metrics_with_fallback(
                play_surface,
                world_surface,
                game_view_profile_index,
                scale,
            );

            let mut play_error: Option<String> = None;
            let mut preview_error: Option<String> = None;
            let mut asset_preview_error: Option<String> = None;
            let mut world_frame_to_sync: Option<(Vec<u8>, u32, u32)> = None;
            let mut asset_preview_frame_to_sync: Option<(Vec<u8>, u32, u32)> = None;
            let mut play_frame_to_sync: Option<(Vec<u8>, u32, u32)> = None;
            let mut play_camera_status: Option<String> = None;
            let mut renderer_advanced = false;
            let mut live_frame: Option<LivePlayFrame> = None;
            // Step the runtime one fixed frame per tick while play mode is
            // running AND not paused -- the backend has no pause concept, so
            // simply not calling `step` holds the simulation. While paused the
            // last live frame stays loaded in the renderers and is re-presented
            // (see the renderer blocks below); we skip only the step here, not
            // the rest of the tick (log drain, dead-session check, profiler).
            if stepping && (viewport_visible || game_view_visible) {
                let (stepped_frame, step_error) = step_play_world(
                    &window,
                    &play_backend,
                    &play_state,
                    &playing,
                    &paused,
                    shared_game_view_render_surface,
                );
                live_frame = stepped_frame;
                play_error = step_error;
                // `step_play_world` drops play mode if the session died.
                play_state_now = *play_state.borrow();
                playing_now = play_state_now.is_active();
            }
            let live_frame_available = live_frame.is_some();
            let viewport_live_snapshot_enabled =
                viewport_should_consume_play_snapshot(play_state_now);
            let viewport_live_frame_available =
                live_frame_available && viewport_live_snapshot_enabled;

            {
                let mut r = renderer.borrow_mut();
                let mut size_changed = false;
                let preview_target_changed =
                    if let Some(metrics) = shared_game_view_render_surface {
                        let (target_width, target_height) = metrics.size();
                        r.set_screen_camera_preview_target(
                            target_width,
                            target_height,
                            metrics.scale_factor,
                        )
                    } else {
                        r.clear_screen_camera_preview_target()
                    };
                if preview_target_changed {
                    request_viewport_frames(
                        &viewport_frame_requests,
                        VIEWPORT_SINGLE_FRAME_REQUEST,
                    );
                }

                // Match the offscreen target to the visible viewport panel, in
                // device pixels. A resize requests one fresh frame; the previous
                // frame is scaled into the new buffer until readback completes.
                let viewport_render_size = viewport_visible
                    .then(|| viewport_render_metrics(world_surface, scale))
                    .flatten();
                if let Some(metrics) = viewport_render_size {
                    let (dw, dh) = metrics.size();
                    let old_size = (r.width(), r.height());
                    r.resize_display(dw, dh, metrics.scale_factor);
                    if (dw, dh) != old_size {
                        size_changed = true;
                        request_viewport_frames(
                            &viewport_frame_requests,
                            VIEWPORT_SINGLE_FRAME_REQUEST,
                        );
                    }
                }

                let pending_readback = r.has_pending_readback();
                let steady_edit_mode = editor_surface_can_poll_pending_readback(
                    drive_world_continuously,
                    viewport_live_frame_available,
                );
                if viewport_visible && pending_readback && steady_edit_mode {
                    if let Some(bytes) = r.poll_pending_frame() {
                        world_frame_to_sync = Some((bytes, r.width(), r.height()));
                        renderer_advanced = true;
                    }
                } else {
                    let requested_frames = *viewport_frame_requests.borrow();
                    let should_render = editor_surface_should_render(
                        drive_world_continuously,
                        viewport_visible,
                        requested_frames,
                        size_changed,
                        viewport_live_frame_available,
                    );
                    if should_render {
                        if let Some(frame) =
                            live_frame.as_ref().filter(|_| viewport_live_snapshot_enabled)
                        {
                            if let Err(err) =
                                r.apply_runtime_snapshot(&frame.live, &frame.ui_canvases)
                            {
                                play_error = Some(format!(
                                    "play world snapshot apply failed: {err}"
                                ));
                            }
                        } else if !playing_now {
                            match sync_authoring_viewport_preview(
                                &host,
                                &mut r,
                                &active_viewport_preview_key,
                            ) {
                                Ok(changed) => {
                                    if changed {
                                        request_viewport_frames(
                                            &viewport_frame_requests,
                                            VIEWPORT_SETTLE_FRAME_REQUESTS,
                                        );
                                    }
                                }
                                Err(err) => {
                                    preview_error = Some(err);
                                }
                            }
                        }

                        if camera_flying {
                            r.fly_view(fly_dir, dt);
                        }

                        if !drive_world_continuously {
                            let mut requests = viewport_frame_requests.borrow_mut();
                            if *requests > 0 {
                                *requests -= 1;
                            }
                        }

                        let bytes = r.render();
                        sync_viewport_view_mode(&window, r.view_mode());
                        if viewport_visible {
                            world_frame_to_sync = Some((bytes, r.width(), r.height()));
                        }
                        renderer_advanced = true;
                    }
                }
            }
            {
                let mut r = asset_preview_renderer.borrow_mut();
                let mut size_changed = false;

                let asset_preview_render_size = asset_preview_visible
                    .then(|| viewport_render_metrics(asset_surface, scale))
                    .flatten();
                if let Some(metrics) = asset_preview_render_size {
                    let (dw, dh) = metrics.size();
                    let old_size = (r.width(), r.height());
                    r.resize_display(dw, dh, metrics.scale_factor);
                    if (dw, dh) != old_size {
                        size_changed = true;
                        request_viewport_frames(
                            &asset_preview_frame_requests,
                            VIEWPORT_SINGLE_FRAME_REQUEST,
                        );
                    }
                }

                let pending_readback = r.has_pending_readback();
                let steady_edit_mode = !drive_asset_preview_continuously;
                if asset_preview_visible && pending_readback && steady_edit_mode {
                    if let Some(bytes) = r.poll_pending_frame() {
                        asset_preview_frame_to_sync = Some((bytes, r.width(), r.height()));
                        renderer_advanced = true;
                    }
                } else {
                    let requested_frames = *asset_preview_frame_requests.borrow();
                    let should_render = drive_asset_preview_continuously
                        || (asset_preview_visible && (requested_frames > 0 || size_changed));
                    if should_render {
                        if !playing_now {
                            match sync_asset_preview(
                                &window,
                                &host,
                                &mut r,
                                &active_asset_preview_key,
                            ) {
                                Ok(changed) => {
                                    if changed {
                                        request_viewport_frames(
                                            &asset_preview_frame_requests,
                                            VIEWPORT_SETTLE_FRAME_REQUESTS,
                                        );
                                    }
                                }
                                Err(err) => {
                                    asset_preview_error = Some(err);
                                }
                            }
                        }

                        if !drive_asset_preview_continuously {
                            let mut requests = asset_preview_frame_requests.borrow_mut();
                            if *requests > 0 {
                                *requests -= 1;
                            }
                        }

                        let bytes = r.render();
                        if asset_preview_visible {
                            asset_preview_frame_to_sync = Some((bytes, r.width(), r.height()));
                        }
                        renderer_advanced = true;
                    }
                }
            }
            {
                let mut r = play_renderer.borrow_mut();
                let mut size_changed = false;

                if let Some(metrics) = play_render_surface.filter(|_| game_view_visible) {
                    let (dw, dh) = metrics.size();
                    let old_size = (r.width(), r.height());
                    r.resize_display(dw, dh, metrics.scale_factor);
                    if (dw, dh) != old_size {
                        size_changed = true;
                        request_viewport_frames(
                            &game_view_frame_requests,
                            VIEWPORT_SINGLE_FRAME_REQUEST,
                        );
                    }
                }

                let pending_readback = r.has_pending_readback();
                let steady_edit_mode = editor_surface_can_poll_pending_readback(
                    drive_play_continuously,
                    live_frame_available,
                );
                if game_view_visible && pending_readback && steady_edit_mode {
                    if let Some(bytes) = r.poll_pending_frame() {
                        play_frame_to_sync = Some((bytes, r.width(), r.height()));
                        play_camera_status = Some(r.runtime_camera_status());
                        renderer_advanced = true;
                    }
                } else {
                    let requested_frames = *game_view_frame_requests.borrow();
                    let should_render = editor_surface_should_render(
                        drive_play_continuously,
                        game_view_visible,
                        requested_frames,
                        size_changed,
                        live_frame_available,
                    );
                    if should_render {
                        if let Some(frame) = live_frame.as_ref() {
                            if let Err(err) =
                                r.apply_runtime_snapshot(&frame.live, &frame.ui_canvases)
                            {
                                play_error = Some(format!(
                                    "game view snapshot apply failed: {err}"
                                ));
                            }
                        } else if !playing_now && !*scrubbing.borrow() {
                            // While scrubbing the timeline, the play view (when
                            // visible alongside the world view) must not reload
                            // the authoring scene over the previewed pose --
                            // `preview_timeline_at` already loaded the sampled
                            // scene into this renderer.
                            match host.borrow().service().to_node_file() {
                                Ok(world) => {
                                    if let Err(err) = r.reload_runtime_world(&world) {
                                        play_error =
                                            Some(format!("game view reload failed: {err}"));
                                    }
                                }
                                Err(err) => {
                                    play_error =
                                        Some(format!("game view serialize failed: {err}"));
                                }
                            }
                        }

                        if !drive_play_continuously {
                            let mut requests = game_view_frame_requests.borrow_mut();
                            if *requests > 0 {
                                *requests -= 1;
                            }
                        }

                        let bytes = r.render_runtime();
                        play_camera_status = Some(r.runtime_camera_status());
                        if game_view_visible {
                            play_frame_to_sync = Some((bytes, r.width(), r.height()));
                        }
                        renderer_advanced = true;
                    }
                }
            }

            // Surface any play-step error to the console now the borrows are free.
            if let Some(msg) = play_error {
                push_console_error(&window, &host, msg, "play");
            }
            if let Some(msg) = preview_error {
                push_console_error(&window, &host, msg, "viewport");
            }
            if let Some(msg) = asset_preview_error {
                push_console_error(&window, &host, msg, "asset preview");
            }
            if let Some((bytes, w, h)) = world_frame_to_sync {
                let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                    &bytes, w, h,
                );
                sync_viewport_frame_surfaces(&window, slint::Image::from_rgba8(buffer));
            }
            if let Some((bytes, w, h)) = asset_preview_frame_to_sync {
                let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                    &bytes, w, h,
                );
                sync_asset_preview_frame_surfaces(&window, slint::Image::from_rgba8(buffer));
            }
            if let Some((bytes, w, h)) = play_frame_to_sync {
                let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                    &bytes, w, h,
                );
                sync_game_view_frame_surfaces(&window, slint::Image::from_rgba8(buffer));
            }
            if let Some(status) = play_camera_status {
                sync_game_view_camera_status_surfaces(&window, status);
            }

            // Refresh the profiler panel from the same engine's ring buffer
            // when it is visible and the renderer produced or consumed a frame.
            if profiler_visible && (profiler_drives_render || renderer_advanced) {
                let (selected, follow_live, enabled) = {
                    let ui = profiler_ui.borrow();
                    let selected = if ui.follow_live { None } else { ui.selected };
                    (selected, ui.follow_live, ui.enabled)
                };
                let snapshot = renderer.borrow().profiler_snapshot(selected);
                sync_profiler_surfaces(&window, &snapshot, follow_live, enabled);
            }

            // Drain engine `tracing` logs into the editor console so they appear
            // in the panel. Cheap when idle (an empty drain); only rebuilds the
            // console rows when new lines actually arrived.
            let logs = log_rx.drain(256);
            if !logs.is_empty() {
                {
                    let mut host = host.borrow_mut();
                    for entry in &logs {
                        host.service_mut()
                            .push_console_entry(log_entry_to_console(entry));
                    }
                }
                sync_console(&window, &host);
            }

            drain_script_build_completions(
                &build_rx,
                ScriptBuildDrain {
                    window: &window,
                    host: &host,
                    play_backend: &play_backend,
                    play_state: &play_state,
                    playing: &playing,
                    paused: &paused,
                    renderer: &renderer,
                    play_renderer: &play_renderer,
                    viewport_frame_requests: &viewport_frame_requests,
                    game_view_frame_requests: &game_view_frame_requests,
                    active_build: &active_build,
                    pending_play_after_build: &pending_play_after_build,
                    project_root: timer_project_root.as_path(),
                },
            );

            drain_platform_build_messages(
                &platform_build_rx,
                PlatformBuildDrain {
                    window: &window,
                    host: &host,
                    active_build: &active_build,
                },
            );

        }
    },
);

    viewport_timer
}
