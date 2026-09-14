use crate::game_view_metrics::{game_view_render_metrics_with_fallback, ViewportSurfaceMetrics};
use crate::live_response::{live_error_response, live_success_response};
use crate::render_coordinator::{readback::capture_size, RenderCoordinator};
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::EditorHostResponse;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveSurface {
    Viewport,
    GameView,
}

pub fn render_frame(
    session: &mut EditorSession,
    render: &RenderCoordinator,
    surface: LiveSurface,
    game_surface: Option<ViewportSurfaceMetrics>,
    scale: f32,
    width: Option<u32>,
    height: Option<u32>,
) -> EditorHostResponse {
    let captured = match surface {
        LiveSurface::Viewport => {
            let (fallback_width, fallback_height) =
                capture_size(width, height, render.viewport_size());
            let fallback = Some(ViewportSurfaceMetrics {
                device_width: fallback_width,
                device_height: fallback_height,
            });
            let preview = game_view_render_metrics_with_fallback(
                game_surface,
                fallback,
                session.presentation().game_view.profile_index,
                scale,
            );
            render.capture_viewport(width, height, preview)
        }
        LiveSurface::GameView => render.capture_session_game_view(session, width, height),
    };
    match captured {
        Ok((bytes, width, height)) => {
            match crate::frame_diagnostics::encode_frame(&bytes, width, height) {
                Ok(frame) => live_success_response(frame),
                Err(error) => live_error_response(&format!("render_frame encode failed: {error}")),
            }
        }
        Err(error) => live_error_response(&error),
    }
}
