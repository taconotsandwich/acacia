use acacia_editor_protocol::EditorHostResponse;
use slint::ComponentHandle;

use crate::MainWindow;

use super::action_context::ActionContext;
use super::game_view_metrics::{game_view_render_metrics_with_fallback, ViewportSurfaceMetrics};
use super::viewport_surfaces::game_view_size_from_surfaces;
use acacia_editor_host::frame_diagnostics::encode_frame;
use acacia_editor_host::live_response::{live_error_response, live_success_response};
use acacia_editor_host::render_coordinator::readback::capture_size;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LiveSurface {
    Viewport,
    GameView,
}

/// Render a live editor view surface and return it as a base64 PNG. An explicit
/// width/height resizes that offscreen target for this capture; the next
/// render-timer tick restores the on-screen panel size.
pub(super) fn live_render_frame(
    window: &MainWindow,
    actions: &ActionContext,
    surface: LiveSurface,
    width: Option<u32>,
    height: Option<u32>,
) -> EditorHostResponse {
    let captured = match surface {
        LiveSurface::Viewport => live_render_viewport_frame(window, actions, width, height),
        LiveSurface::GameView => actions.render().capture_session_game_view(
            &mut actions.session().borrow_mut(),
            width,
            height,
        ),
    };
    let (bytes, width, height) = match captured {
        Ok(captured) => captured,
        Err(err) => return live_error_response(&err),
    };
    match encode_frame(&bytes, width, height) {
        Ok(frame) => live_success_response(frame),
        Err(err) => live_error_response(&format!("render_frame encode failed: {err}")),
    }
}

fn live_render_viewport_frame(
    window: &MainWindow,
    actions: &ActionContext,
    width: Option<u32>,
    height: Option<u32>,
) -> Result<(Vec<u8>, u32, u32), String> {
    let scale = window.window().scale_factor();
    let (game_width_logical, game_height_logical) =
        game_view_size_from_surfaces(window, actions.ui().floating_windows());
    let game_surface =
        ViewportSurfaceMetrics::from_logical(game_width_logical, game_height_logical, scale);
    let (fallback_width, fallback_height) =
        capture_size(width, height, actions.render().viewport_size());
    let fallback_surface = Some(ViewportSurfaceMetrics {
        device_width: fallback_width,
        device_height: fallback_height,
    });
    let preview_target = game_view_render_metrics_with_fallback(
        game_surface,
        fallback_surface,
        actions
            .session()
            .borrow()
            .presentation()
            .game_view
            .profile_index,
        scale,
    );
    actions
        .render()
        .capture_viewport(width, height, preview_target)
}
