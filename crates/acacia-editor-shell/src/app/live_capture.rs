use acacia_editor_protocol::EditorHostResponse;
use base64::Engine as _;
use slint::ComponentHandle;

use crate::{GameViewContract, MainWindow};

use super::action_context::ActionContext;
use super::game_view::{game_view_render_metrics_with_fallback, ViewportSurfaceMetrics};
use super::live_response::{encode_png, live_error_response, live_success_response};
use super::render_coordinator::GameViewCapture;
use super::summarize;
use super::viewport_surfaces::game_view_size_from_surfaces;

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
        LiveSurface::GameView => live_render_game_view_frame(window, actions, width, height),
    };
    let (bytes, width, height) = match captured {
        Ok(captured) => captured,
        Err(err) => return live_error_response(&err),
    };
    match encode_png(&bytes, width, height) {
        Ok(png) => {
            let (non_blank, mean_luma) = summarize(&bytes);
            let encoded = base64::engine::general_purpose::STANDARD.encode(&png);
            live_success_response(serde_json::json!({
                "width": width,
                "height": height,
                "nonBlank": non_blank,
                "meanLuma": mean_luma,
                "pngBase64": encoded,
            }))
        }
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
    let game_view = window.global::<GameViewContract>();
    let preview_target = game_view_render_metrics_with_fallback(
        game_surface,
        fallback_surface,
        game_view.get_game_view_profile_index(),
        scale,
    );
    actions
        .render()
        .capture_viewport(width, height, preview_target)
}

fn live_render_game_view_frame(
    _window: &MainWindow,
    actions: &ActionContext,
    width: Option<u32>,
    height: Option<u32>,
) -> Result<(Vec<u8>, u32, u32), String> {
    let (capture_width, capture_height) =
        capture_size(width, height, actions.render().game_view_size());
    if actions.session().borrow().play_session_state().is_active() {
        let frame = {
            let mut session = actions.session().borrow_mut();
            session.set_play_viewport_size(capture_width, capture_height)?;
            session.play_frame()?
        };
        actions
            .render()
            .capture_game_view(width, height, GameViewCapture::Play(&frame))
    } else {
        let world = actions
            .session()
            .borrow()
            .to_node_file()
            .map_err(|err| format!("game view serialize failed: {err}"))?;
        actions
            .render()
            .capture_game_view(width, height, GameViewCapture::Authoring(&world))
    }
}

fn capture_size(width: Option<u32>, height: Option<u32>, current: (u32, u32)) -> (u32, u32) {
    match (width, height) {
        (Some(width), Some(height)) => (width.clamp(1, 4096), height.clamp(1, 4096)),
        _ => current,
    }
}

#[cfg(test)]
mod tests {
    use super::capture_size;

    #[test]
    fn explicit_capture_size_drives_hidden_surface_fallback() {
        assert_eq!(capture_size(Some(640), Some(360), (1280, 720)), (640, 360));
        assert_eq!(capture_size(Some(0), Some(5000), (1280, 720)), (1, 4096));
        assert_eq!(capture_size(Some(640), None, (1280, 720)), (1280, 720));
    }
}
