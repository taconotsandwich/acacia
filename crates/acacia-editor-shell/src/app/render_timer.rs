use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use glam::Vec3;
use slint::ComponentHandle;

use crate::viewport_contract::ViewportPresentation;
use crate::{GameViewContract, MainWindow};

use super::action_context::ActionContext;
use super::background_work::BackgroundWorkTick;
use super::console::push_console_error;
use super::game_view_metrics::{
    game_view_render_metrics, game_view_render_metrics_with_fallback, ViewportSurfaceMetrics,
};
use acacia_editor::session::PlayFrame;

use super::play_runtime::step_play_world;
use super::surface_sync::{sync_game_view_camera_status_surfaces, sync_profiler_surfaces};
use super::viewport_surfaces::{
    asset_preview_size_from_surfaces, game_view_size_from_surfaces,
    sync_asset_preview_frame_surfaces, sync_game_view_frame_surfaces, sync_viewport_frame_surfaces,
    viewport_size_from_surfaces,
};
use super::EDITOR_VIEWPORT_FRAME_INTERVAL_MS;
use acacia_editor::presentation::play::{
    play_should_step_state, viewport_should_consume_play_snapshot,
};
use acacia_editor_host::render_coordinator::surfaces::{
    AssetPreviewSurfaceDrive, GameViewSurfaceDrive, VisibleSurfaceDrive, VisibleSurfaceTick,
    WorldViewportSurfaceDrive,
};
use acacia_editor_host::viewport_input::ViewportInput;

pub(super) fn start_viewport_timer(
    window: &MainWindow,
    actions: &ActionContext,
    input: &Rc<RefCell<ViewportInput>>,
) -> slint::Timer {
    let weak = window.as_weak();
    let viewport_timer = slint::Timer::default();
    let mut last_tick = Instant::now();
    viewport_timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(EDITOR_VIEWPORT_FRAME_INTERVAL_MS),
        {
            let actions = actions.clone();
            let input = Rc::clone(input);
            move || {
                let Some(window) = weak.upgrade() else {
                    return;
                };
                let render = actions.render();
                let dock = actions.dock();
                let session = actions.session();
                let floating_windows = actions.ui().floating_windows();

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
                    let session = actions.session().borrow();
                        let ui = &session.presentation().profiler;
                    profiler_visible && ui.enabled && ui.follow_live
                };
                let mut play_state_now = session.borrow().play_session_state();
                let mut playing_now = play_state_now.is_active();
                // While paused, play mode is still active but the simulation is
                // held: we don't step and we don't drive the viewports
                // continuously (the last frame stays put). A Step request bumps the
                // frame-request counters to present a single advanced frame.
                let stepping = play_should_step_state(play_state_now);
                let fly_dir = input.borrow().fly_dir();
                let camera_flying = viewport_visible && fly_dir != Vec3::ZERO;
                let scale = window.window().scale_factor();
                let (world_w_log, world_h_log) =
                    viewport_size_from_surfaces(&window, floating_windows);
                let (asset_w_log, asset_h_log) =
                    asset_preview_size_from_surfaces(&window, floating_windows);
                let (play_w_log, play_h_log) =
                    game_view_size_from_surfaces(&window, floating_windows);
                let world_surface =
                    ViewportSurfaceMetrics::from_logical(world_w_log, world_h_log, scale);
                let asset_surface =
                    ViewportSurfaceMetrics::from_logical(asset_w_log, asset_h_log, scale);
                let play_surface =
                    ViewportSurfaceMetrics::from_logical(play_w_log, play_h_log, scale);
                let game_view = window.global::<GameViewContract>();
                let game_view_profile_index = game_view.get_game_view_profile_index();
                let play_render_surface =
                    game_view_render_metrics(play_surface, game_view_profile_index, scale);
                let shared_game_view_render_surface = game_view_render_metrics_with_fallback(
                    play_surface,
                    world_surface,
                    game_view_profile_index,
                    scale,
                );

                let mut play_error: Option<String> = None;
                let mut live_frame: Option<PlayFrame> = None;
                // Step the runtime one fixed frame per tick while play mode is
                // running AND not paused -- the backend has no pause concept, so
                // simply not calling `step` holds the simulation. While paused the
                // last live frame stays loaded in the renderers and is re-presented
                // (see the renderer blocks below); we skip only the step here, not
                // the rest of the tick (log drain, dead-session check, profiler).
                if stepping && (viewport_visible || game_view_visible) {
                    let (stepped_frame, step_error) = step_play_world(
                        &window,
                        floating_windows,
                        session,
                        shared_game_view_render_surface,
                    );
                    live_frame = stepped_frame;
                    play_error = step_error;
                    // `step_play_world` drops play mode if the session died.
                    play_state_now = session.borrow().play_session_state();
                    playing_now = play_state_now.is_active();
                }
                let live_frame_available = live_frame.is_some();
                let viewport_live_snapshot_enabled =
                    viewport_should_consume_play_snapshot(play_state_now);
                let viewport_live_frame_available =
                    live_frame_available && viewport_live_snapshot_enabled;

                let read_session = session.borrow();
                let selection = acacia_editor::presentation::preview::AssetPreviewSelection::from_snapshot(&read_session.snapshot());
                let VisibleSurfaceTick {
                    world_frame: world_frame_to_sync,
                    viewport_view_mode,
                    asset_preview_frame: asset_preview_frame_to_sync,
                    asset_preview_image: asset_preview_image_to_sync,
                    game_view_frame: play_frame_to_sync,
                    play_error: surface_play_error,
                    viewport_error: preview_error,
                    asset_preview_error,
                    game_view_camera_status: play_camera_status,
                    renderer_advanced,
                } = render.drive_visible_surfaces(VisibleSurfaceDrive {
                    world: WorldViewportSurfaceDrive {
                        session: &read_session,
                        visible: viewport_visible,
                        surface: world_surface,
                        scale,
                        profiler_drives_render,
                        camera_flying,
                        fly_dir,
                        dt,
                        preview_target: shared_game_view_render_surface,
                        live_frame: live_frame.as_ref(),
                        live_snapshot_enabled: viewport_live_snapshot_enabled,
                        live_frame_available: viewport_live_frame_available,
                        playing: playing_now,
                    },
                    asset_preview: AssetPreviewSurfaceDrive {
                        selection: &selection,
                        session: &read_session,
                        visible: asset_preview_visible,
                        surface: asset_surface,
                        scale,
                        preview_target: shared_game_view_render_surface,
                        playing: playing_now,
                    },
                    game_view: GameViewSurfaceDrive {
                        session: &read_session,
                        visible: game_view_visible,
                        render_surface: play_render_surface,
                        stepping,
                        live_frame: live_frame.as_ref(),
                        playing: playing_now,
                    },
                });
                drop(read_session);
                if let Some(err) = surface_play_error {
                    play_error = Some(err);
                }

                // Surface any play-step error to the console now the borrows are free.
                if let Some(msg) = play_error {
                    push_console_error(
                        &window,
                        session,
                        actions.ui().floating_windows(),
                        msg,
                        "play",
                    );
                }
                if let Some(msg) = preview_error {
                    push_console_error(
                        &window,
                        session,
                        actions.ui().floating_windows(),
                        msg,
                        "viewport",
                    );
                }
                if let Some(msg) = asset_preview_error {
                    push_console_error(
                        &window,
                        session,
                        actions.ui().floating_windows(),
                        msg,
                        "asset preview",
                    );
                }
                if let Some(ViewportPresentation { image, overlay, .. }) = world_frame_to_sync.map(crate::viewport::present_frame) {
                    sync_viewport_frame_surfaces(&window, floating_windows, image, overlay);
                }
                if let Some(mode) = viewport_view_mode {
                    super::viewport_surfaces::sync_viewport_view_mode(
                        &window,
                        floating_windows,
                        mode,
                    );
                }
                if let Some(ViewportPresentation { image, overlay, .. }) = asset_preview_frame_to_sync.map(crate::viewport::present_frame) {
                    sync_asset_preview_frame_surfaces(&window, floating_windows, image, overlay);
                }
                if let Some(asset) = asset_preview_image_to_sync {
                    if let Some(image) = actions.ui().thumbnails().image_preview_for(&asset, session.borrow().project_path()) {
                    sync_asset_preview_frame_surfaces(
                        &window,
                        floating_windows,
                        image,
                        slint::Image::default(),
                    );
                }
                }
                if let Some(ViewportPresentation { image, .. }) = play_frame_to_sync.map(crate::viewport::present_frame) {
                    sync_game_view_frame_surfaces(&window, floating_windows, image);
                }
                if let Some(status) = play_camera_status {
                    sync_game_view_camera_status_surfaces(&window, floating_windows, status);
                }

                // Refresh the profiler panel from the same engine's ring buffer
                // when it is visible and the renderer produced or consumed a frame.
                if profiler_visible && (profiler_drives_render || renderer_advanced) {
                    let (selected, follow_live, enabled) = {
                        let session = actions.session().borrow();
                        let ui = &session.presentation().profiler;
                        let selected = if ui.follow_live { None } else { ui.selected };
                        (selected, ui.follow_live, ui.enabled)
                    };
                    let snapshot = render.profiler_snapshot(selected);
                    sync_profiler_surfaces(
                        &window,
                        &snapshot,
                        follow_live,
                        enabled,
                        floating_windows,
                    );
                }

                super::background_work::tick(actions.background(), BackgroundWorkTick {
                    window: &window,
                    session,
                    render,
                    play_presentation: actions.play_presentation(),
                    managed_editor: actions.managed_editor(),
                    ui: actions.ui(),
                });
            }
        },
    );

    viewport_timer
}
