use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use acacia_console::LogCollectorReceiver;
use acacia_editor::host::EditorHost;
use acacia_editor::project::BuildCancelHandle;
use acacia_editor::service::{EditorJobId, EditorRefreshHint};
use acacia_editor_runtime::RuntimePlayBackend;
use glam::Vec3;
use slint::ComponentHandle;

use crate::dock::bind::DockState;
use crate::viewport_contract::ViewportRenderer;
use crate::{EditorBridge, MainWindow};

use super::app_state::ProfilerUiState;
use super::build_jobs::{
    drain_platform_build_messages, drain_script_build_completions, BuildScriptsCompletion,
    PlatformBuildDrain, PlatformBuildMessage, ScriptBuildDrain,
};
use super::console::{log_entry_to_console, push_console_error, sync_console};
use super::game_view::{
    game_view_render_metrics, game_view_render_metrics_with_fallback, ViewportSurfaceMetrics,
};
use super::import_watcher::{ImportWatcher, ImportedAssetFingerprintTracker};
use super::model_thumbnails::{drive_thumbnail_surface, ThumbnailQueue};
use super::play_runtime::{step_play_world, LivePlayFrame};
use super::play_session::{
    play_should_step_state, viewport_should_consume_play_snapshot, PlaySessionState,
};
use super::render_timer_surfaces::{
    drive_asset_preview_surface, drive_game_view_surface, drive_world_viewport_surface,
    SurfaceFrame,
};
use super::surface_sync::{
    sync_game_view_camera_status_surfaces, sync_hints_surfaces, sync_profiler_surfaces,
};
use super::viewport_input::ViewportInput;
use super::viewport_preview::ViewportPreviewKey;
use super::viewport_reflect::reflect_world_to_viewport;
use super::viewport_surfaces::{
    asset_preview_size_from_surfaces, game_view_size_from_surfaces,
    sync_asset_preview_frame_surfaces, sync_game_view_frame_surfaces, sync_viewport_frame_surfaces,
    viewport_size_from_surfaces,
};
use super::{
    request_viewport_frames, EDITOR_VIEWPORT_FRAME_INTERVAL_MS, THUMBS,
    VIEWPORT_SETTLE_FRAME_REQUESTS,
};

pub(super) fn start_viewport_timer(
    window: &MainWindow,
    log_rx: LogCollectorReceiver,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    asset_preview_renderer: &Rc<RefCell<ViewportRenderer>>,
    play_renderer: &Rc<RefCell<ViewportRenderer>>,
    thumbnail_renderer: &Rc<RefCell<ViewportRenderer>>,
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
    managed_editor: &Rc<RefCell<crate::managed_editor::ManagedEditorDeclarations>>,
    build_rx: std::sync::mpsc::Receiver<BuildScriptsCompletion>,
    platform_build_rx: std::sync::mpsc::Receiver<PlatformBuildMessage>,
    import_watcher: Option<ImportWatcher>,
) -> slint::Timer {
    let weak = window.as_weak();
    let viewport_timer = slint::Timer::default();
    let mut last_tick = Instant::now();
    let initial_assets = host.borrow().service().snapshot().assets;
    let mut imported_asset_fingerprints = ImportedAssetFingerprintTracker::new(&initial_assets);
    let mut last_import_fingerprint_scan = Instant::now();
    viewport_timer.start(
    slint::TimerMode::Repeated,
    Duration::from_millis(EDITOR_VIEWPORT_FRAME_INTERVAL_MS),
    {
        let renderer = Rc::clone(&renderer);
        let asset_preview_renderer = Rc::clone(&asset_preview_renderer);
        let play_renderer = Rc::clone(&play_renderer);
        let thumbnail_renderer = Rc::clone(&thumbnail_renderer);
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
        let managed_editor = Rc::clone(&managed_editor);
        // Moved (not cloned): this timer is the sole drain of the build channels.
        let build_rx = build_rx;
        let platform_build_rx = platform_build_rx;
        // Moved (not cloned): this timer solely owns and drives the auto-import
        // watcher. `None` when the watcher could not be established (logged at
        // startup); the editor runs without background auto-import.
        let mut import_watcher = import_watcher;
        // Owned by this timer: the one-model-at-a-time thumbnail render pipeline.
        let mut thumbnail_queue = ThumbnailQueue::new();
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

            let world_tick = drive_world_viewport_surface(
                &window,
                &host,
                &renderer,
                &viewport_frame_requests,
                &active_viewport_preview_key,
                viewport_visible,
                world_surface,
                scale,
                profiler_drives_render,
                camera_flying,
                fly_dir,
                dt,
                shared_game_view_render_surface,
                live_frame.as_ref(),
                viewport_live_snapshot_enabled,
                viewport_live_frame_available,
                playing_now,
            );
            if let Some(err) = world_tick.play_error {
                play_error = Some(err);
            }
            let preview_error = world_tick.preview_error;
            let world_frame_to_sync = world_tick.frame;
            renderer_advanced |= world_tick.advanced;
            let asset_preview_tick = drive_asset_preview_surface(
                &window,
                &host,
                &asset_preview_renderer,
                &asset_preview_frame_requests,
                &active_asset_preview_key,
                asset_preview_visible,
                asset_surface,
                scale,
                shared_game_view_render_surface,
                playing_now,
            );
            let asset_preview_error = asset_preview_tick.error;
            let asset_preview_image_to_sync = asset_preview_tick.image;
            let asset_preview_frame_to_sync = asset_preview_tick.frame;
            renderer_advanced |= asset_preview_tick.advanced;
            let game_view_tick = drive_game_view_surface(
                &host,
                &play_renderer,
                &game_view_frame_requests,
                game_view_visible,
                play_render_surface,
                stepping,
                live_frame.as_ref(),
                playing_now,
                *scrubbing.borrow(),
            );
            if let Some(err) = game_view_tick.play_error {
                play_error = Some(err);
            }
            let play_frame_to_sync = game_view_tick.frame;
            let play_camera_status = game_view_tick.camera_status;
            renderer_advanced |= game_view_tick.advanced;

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
            if let Some(SurfaceFrame { bytes, width, height }) = world_frame_to_sync {
                let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                    &bytes, width, height,
                );
                sync_viewport_frame_surfaces(&window, slint::Image::from_rgba8(buffer));
            }
            if let Some(SurfaceFrame { bytes, width, height }) = asset_preview_frame_to_sync {
                let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                    &bytes, width, height,
                );
                sync_asset_preview_frame_surfaces(&window, slint::Image::from_rgba8(buffer));
            }
            if let Some(image) = asset_preview_image_to_sync {
                sync_asset_preview_frame_surfaces(&window, image);
            }
            if let Some(SurfaceFrame { bytes, width, height }) = play_frame_to_sync {
                let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                    &bytes, width, height,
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
                    managed_editor: &managed_editor,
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

            // Absorb filesystem events, resolve finished import workers, and spawn
            // the next debounced batch. Cheap when idle (drains empty channels).
            let mut asset_changes = import_watcher
                .as_mut()
                .map(|watcher| watcher.tick(&window, &host))
                .unwrap_or_default();
            let fingerprint_scan_due = now.duration_since(last_import_fingerprint_scan)
                >= Duration::from_millis(400);
            if !asset_changes.is_empty() || fingerprint_scan_due {
                let assets = host.borrow().service().snapshot().assets;
                asset_changes.extend(imported_asset_fingerprints.update(&assets));
                last_import_fingerprint_scan = now;
            }
            if !asset_changes.is_empty() {
                for persistent_renderer in [
                    &renderer,
                    &asset_preview_renderer,
                    &play_renderer,
                    &thumbnail_renderer,
                ] {
                    persistent_renderer.borrow_mut().refresh_imported_assets(
                        &asset_changes.changed,
                        &asset_changes.removed,
                    );
                }

                // A model render also depends on material and texture subassets,
                // whose ids/fingerprints are not represented in the top-level
                // model thumbnail key. Drop all rendered-model state and refresh
                // the asset surfaces now so stale pixels disappear immediately.
                thumbnail_queue.invalidate_all();
                THUMBS.with(|thumbs| thumbs.clear_renders());
                let snapshot = host.borrow().service().snapshot();
                sync_hints_surfaces(&window, &snapshot, &[EditorRefreshHint::Assets]);
                *active_asset_preview_key.borrow_mut() = None;
                request_viewport_frames(
                    &viewport_frame_requests,
                    VIEWPORT_SETTLE_FRAME_REQUESTS,
                );
                request_viewport_frames(
                    &asset_preview_frame_requests,
                    VIEWPORT_SETTLE_FRAME_REQUESTS,
                );
                request_viewport_frames(
                    &game_view_frame_requests,
                    VIEWPORT_SETTLE_FRAME_REQUESTS,
                );
                reflect_world_to_viewport(&window, &host);
            }

            // Advance the model-thumbnail pipeline by one step (renders at most
            // one model per tick, throttled and non-blocking; a no-op when the
            // dedicated thumbnail device is unavailable).
            drive_thumbnail_surface(&window, &host, &thumbnail_renderer, &mut thumbnail_queue);
        }
    },
);

    viewport_timer
}
