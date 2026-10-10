use crate::viewport_contract::{ViewportPresentation, ViewportRenderer};

#[cfg(feature = "editor-package-acacia-rendering3d")]
pub(crate) mod presentation {
    use acacia_editor::viewport::ViewportPresentationSurface;
    use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

    use super::{ViewportPresentation, ViewportRenderer};

    pub(crate) fn poll_pending_presentation(
        renderer: &mut ViewportRenderer,
    ) -> Option<ViewportPresentation> {
        let (surface, frame, overlay) = renderer.presentation_frame(None)?;
        Some(readback_presentation(surface, frame, overlay))
    }

    pub(super) fn readback_presentation(
        surface: ViewportPresentationSurface,
        frame: &[u8],
        overlay_frame: Option<Vec<u8>>,
    ) -> ViewportPresentation {
        let pixels =
            SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(frame, surface.width, surface.height);
        ViewportPresentation {
            image: Image::from_rgba8(pixels),
            overlay: authoring_overlay_image(
                overlay_frame.as_deref(),
                surface.width,
                surface.height,
            ),
            surface,
        }
    }

    fn authoring_overlay_image(frame: Option<&[u8]>, width: u32, height: u32) -> Image {
        let Some(frame) = frame else {
            return Image::default();
        };
        if !frame.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0) {
            return Image::default();
        }
        let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(frame, width, height);
        Image::from_rgba8_premultiplied(buffer)
    }
}

#[cfg(not(feature = "editor-package-acacia-rendering3d"))]
pub(crate) mod presentation {
    use super::{ViewportPresentation, ViewportRenderer};

    pub(crate) fn poll_pending_presentation(
        _renderer: &mut ViewportRenderer,
    ) -> Option<ViewportPresentation> {
        None
    }
}

#[cfg(feature = "editor-package-acacia-rendering3d")]
pub(crate) mod rendering {
    use acacia_editor::viewport::ViewportSurfaceKind;

    use super::presentation::readback_presentation;
    use super::{ViewportPresentation, ViewportRenderer};

    pub(crate) fn render_presented(
        renderer: &mut ViewportRenderer,
    ) -> Option<ViewportPresentation> {
        render_presented_with_surface(renderer, ViewportSurfaceKind::EditorWorld)
    }

    pub(crate) fn render_runtime_presented(
        renderer: &mut ViewportRenderer,
    ) -> Option<ViewportPresentation> {
        render_presented_with_surface(renderer, ViewportSurfaceKind::RuntimeGameView)
    }

    fn render_presented_with_surface(
        renderer: &mut ViewportRenderer,
        surface: ViewportSurfaceKind,
    ) -> Option<ViewportPresentation> {
        let (surface, frame, overlay) = renderer.presentation_frame(Some(surface))?;
        Some(readback_presentation(surface, frame, overlay))
    }
}

#[cfg(not(feature = "editor-package-acacia-rendering3d"))]
pub(crate) mod rendering {
    use super::{ViewportPresentation, ViewportRenderer};

    pub(crate) fn render_presented(
        _renderer: &mut ViewportRenderer,
    ) -> Option<ViewportPresentation> {
        None
    }

    pub(crate) fn render_runtime_presented(
        _renderer: &mut ViewportRenderer,
    ) -> Option<ViewportPresentation> {
        None
    }
}

#[cfg(all(test, feature = "editor-package-acacia-rendering3d"))]
use acacia_editor_host::viewport::gpu_ready_or_skip;
#[cfg(all(test, feature = "editor-package-acacia-rendering3d"))]
mod readback {
    pub(super) use acacia_editor_host::viewport::opaque_black;
}

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[cfg(test)]
#[path = "tests/viewport/presentation_tests/mod.rs"]
mod presentation_tests;
