use crate::viewport_contract::{AuthoringOverlay, ViewportRenderer};
use acacia_editor::viewport::{ViewportPresentationSurface, ViewportSurfaceKind};

pub struct ViewportReadbackFrame {
    pub surface: ViewportPresentationSurface,
    pub pixels: Vec<u8>,
    pub overlay: Option<AuthoringOverlay>,
}

pub fn capture_presentation(
    renderer: &mut ViewportRenderer,
    surface: Option<ViewportSurfaceKind>,
) -> Option<ViewportReadbackFrame> {
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    {
        let (surface, pixels, overlay) = renderer.presentation_frame(surface)?;
        Some(ViewportReadbackFrame {
            surface,
            pixels: pixels.to_vec(),
            overlay,
        })
    }
    #[cfg(not(feature = "editor-package-acacia-rendering3d"))]
    {
        let _ = (renderer, surface);
        None
    }
}

impl super::RenderCoordinator {
    pub fn capture_session_game_view(
        &self,
        session: &mut acacia_editor::session::EditorSession,
        width: Option<u32>,
        height: Option<u32>,
    ) -> Result<(Vec<u8>, u32, u32), String> {
        let (capture_width, capture_height) = capture_size(width, height, self.game_view_size());
        if session.play_session_state().is_active() {
            session.set_play_viewport_size(capture_width, capture_height)?;
            let frame = session.play_frame()?;
            self.capture_game_view(width, height, super::GameViewCapture::Play(&frame))
        } else {
            let world = session
                .to_node_file()
                .map_err(|err| format!("game view serialize failed: {err}"))?;
            self.capture_game_view(width, height, super::GameViewCapture::Authoring(&world))
        }
    }
}

pub fn capture_size(width: Option<u32>, height: Option<u32>, current: (u32, u32)) -> (u32, u32) {
    match (width, height) {
        (Some(width), Some(height)) => (width.clamp(1, 4096), height.clamp(1, 4096)),
        _ => current,
    }
}

#[cfg(test)]
#[path = "../tests/render_capture.rs"]
mod tests;

#[cfg(all(test, feature = "editor-package-acacia-rendering3d"))]
#[path = "../tests/readback_presentation.rs"]
mod presentation_tests;
