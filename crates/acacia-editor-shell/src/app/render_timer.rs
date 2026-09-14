use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::ComponentHandle;

use crate::viewport_contract::ViewportPresentation;
use crate::{GameViewContract, MainWindow};

use super::action_context::ActionContext;
use super::background_work::BackgroundWorkTick;
use super::console::push_console_error;
use super::game_view_metrics::ViewportSurfaceMetrics;
use super::play_session::sync_play_session_state;
use super::surface_sync::{sync_game_view_camera_status_surfaces, sync_profiler_surfaces};
use super::viewport_surfaces::{
    asset_preview_size_from_surfaces, game_view_size_from_surfaces,
    sync_asset_preview_frame_surfaces, sync_game_view_frame_surfaces, sync_viewport_frame_surfaces,
    viewport_size_from_surfaces,
};
use super::EDITOR_VIEWPORT_FRAME_INTERVAL_MS;
use acacia_editor_host::render_coordinator::surfaces::VisibleSurfaceTick;
use acacia_editor_host::render_coordinator::tick::{EditorFrameUpdate, EditorSurfaceMetrics};
use acacia_editor_host::viewport_input::ViewportInput;

pub(super) fn start_viewport_timer(
    window: &MainWindow,
    actions: &ActionContext,
    input: &Rc<RefCell<ViewportInput>>,
) -> slint::Timer {
    let weak = window.as_weak();
    let viewport_timer = slint::Timer::default();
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
                let EditorFrameUpdate {
                    surfaces,
                    play_state,
                    profiler,
                } = render.tick_visible(
                    &mut session.borrow_mut(),
                    &dock.borrow(),
                    &input.borrow(),
                    EditorSurfaceMetrics {
                        world: world_surface,
                        asset_preview: asset_surface,
                        game_view: play_surface,
                        scale,
                        game_view_profile_index: window
                            .global::<GameViewContract>()
                            .get_game_view_profile_index(),
                    },
                    Instant::now(),
                );
                sync_play_session_state(&window, floating_windows, play_state);
                let VisibleSurfaceTick {
                    world_frame: world_frame_to_sync,
                    viewport_view_mode,
                    asset_preview_frame: asset_preview_frame_to_sync,
                    asset_preview_image: asset_preview_image_to_sync,
                    game_view_frame: play_frame_to_sync,
                    play_error,
                    viewport_error: preview_error,
                    asset_preview_error,
                    game_view_camera_status: play_camera_status,
                    ..
                } = surfaces;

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
                if let Some(ViewportPresentation { image, overlay, .. }) =
                    world_frame_to_sync.map(crate::viewport::present_frame)
                {
                    sync_viewport_frame_surfaces(&window, floating_windows, image, overlay);
                }
                if let Some(mode) = viewport_view_mode {
                    super::viewport_surfaces::sync_viewport_view_mode(
                        &window,
                        floating_windows,
                        mode,
                    );
                }
                if let Some(ViewportPresentation { image, overlay, .. }) =
                    asset_preview_frame_to_sync.map(crate::viewport::present_frame)
                {
                    sync_asset_preview_frame_surfaces(&window, floating_windows, image, overlay);
                }
                if let Some(asset) = asset_preview_image_to_sync {
                    if let Some(image) = actions
                        .ui()
                        .thumbnails()
                        .image_preview_for(&asset, session.borrow().project_path())
                    {
                        sync_asset_preview_frame_surfaces(
                            &window,
                            floating_windows,
                            image,
                            slint::Image::default(),
                        );
                    }
                }
                if let Some(ViewportPresentation { image, .. }) =
                    play_frame_to_sync.map(crate::viewport::present_frame)
                {
                    sync_game_view_frame_surfaces(&window, floating_windows, image);
                }
                if let Some(status) = play_camera_status {
                    sync_game_view_camera_status_surfaces(&window, floating_windows, status);
                }

                if let Some(profiler) = profiler {
                    sync_profiler_surfaces(
                        &window,
                        &profiler.snapshot,
                        profiler.follow_live,
                        profiler.enabled,
                        floating_windows,
                    );
                }

                super::background_work::tick(
                    actions.background(),
                    BackgroundWorkTick {
                        window: &window,
                        session,
                        render,
                        play_presentation: actions.play_presentation(),
                        managed_editor: actions.managed_editor(),
                        ui: actions.ui(),
                    },
                );
            }
        },
    );

    viewport_timer
}
