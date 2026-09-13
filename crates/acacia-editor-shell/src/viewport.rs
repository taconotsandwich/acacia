use crate::viewport_contract::ViewportPresentation;
use acacia_editor_host::render_coordinator::readback::ViewportReadbackFrame;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

pub(crate) fn present_frame(frame: ViewportReadbackFrame) -> ViewportPresentation {
    let surface = frame.surface;
    let pixels = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &frame.pixels,
        surface.width,
        surface.height,
    );
    let overlay = match frame.overlay {
        Some(bytes) if bytes.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0) => {
            let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                &bytes,
                surface.width,
                surface.height,
            );
            Image::from_rgba8_premultiplied(buffer)
        }
        _ => Image::default(),
    };
    let presentation = ViewportPresentation {
        surface,
        image: Image::from_rgba8(pixels),
        overlay,
    };
    debug_assert_eq!(presentation.surface.width, presentation.image.size().width);
    debug_assert_eq!(
        presentation.surface.height,
        presentation.image.size().height
    );
    presentation
}

#[cfg(all(test, feature = "editor-package-acacia-rendering3d"))]
mod rendering {
    use crate::viewport_contract::{ViewportPresentation, ViewportRenderer};
    use acacia_editor::viewport::ViewportSurfaceKind;
    use acacia_editor_host::render_coordinator::readback::capture_presentation;
    pub(super) fn render_presented(
        renderer: &mut ViewportRenderer,
    ) -> Option<ViewportPresentation> {
        capture_presentation(renderer, Some(ViewportSurfaceKind::EditorWorld))
            .map(super::present_frame)
    }
}

#[cfg(all(test, feature = "editor-package-acacia-rendering3d"))]
use acacia_editor_host::viewport::gpu_ready_or_skip;
#[cfg(all(test, feature = "editor-package-acacia-rendering3d"))]
#[path = "tests/viewport/readback/mod.rs"]
mod readback;

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[cfg(test)]
#[path = "tests/viewport/presentation_tests/mod.rs"]
mod presentation_tests;
