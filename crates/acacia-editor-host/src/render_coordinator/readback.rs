use crate::viewport_contract::ViewportRenderer;
use acacia_editor::viewport::{ViewportPresentationSurface, ViewportSurfaceKind};

pub struct ViewportReadbackFrame {
    pub surface: ViewportPresentationSurface,
    pub pixels: Vec<u8>,
    pub overlay: Option<Vec<u8>>,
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
