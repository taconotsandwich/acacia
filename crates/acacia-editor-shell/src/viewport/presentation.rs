use std::time::Duration;

use acacia_editor::viewport::{
    ViewportOverlayPlane, ViewportPresentationSurface, ViewportReadiness, ViewportSurfaceKind,
    ViewportTextureId,
};
use acacia_gpu::GpuDevice;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

#[cfg(feature = "editor-package-acacia-rendering2d")]
use super::drawing::clear_rgba_rect;
#[cfg(feature = "editor-package-acacia-rendering2d")]
use super::drawing::draw_editor_2d_grid;
use super::drawing::restore_rgba_rect;
use super::readback::poll_readback;
use super::{RenderSurface, ViewportGpuState, ViewportRenderer};
use crate::viewport_contract::ViewportPresentation;

impl ViewportRenderer {
    /// Whether the viewport still has a usable GPU device. An initially
    /// unavailable device yields the correctly sized black placeholder;
    /// a device lost after presentation freezes the last completed frame.
    pub fn gpu_ready(&self) -> bool {
        self.gpu_state == ViewportGpuState::Ready
    }

    pub fn has_pending_readback(&self) -> bool {
        self.pending_readback.is_some()
    }

    pub fn poll_pending_frame(&mut self) -> Option<Vec<u8>> {
        if !self.gpu_ready() || self.pending_readback.is_none() {
            return None;
        }
        let (completed, device_lost) = {
            let gpu = self
                .app
                .world
                .get_resource::<GpuDevice>()
                .expect("ready GPU state implies GpuDevice present");
            let completed = poll_readback(&mut self.pending_readback, &mut self.last_frame, &gpu);
            (completed, gpu.is_device_lost())
        };
        self.apply_device_loss(device_lost);
        if completed {
            self.completed_readbacks += 1;
            Some(self.presentable_frame())
        } else {
            None
        }
    }

    pub fn poll_pending_presentation(&mut self) -> Option<ViewportPresentation> {
        self.poll_pending_frame()?;
        Some(self.readback_presentation())
    }

    pub(super) fn readback_presentation(&self) -> ViewportPresentation {
        let pixels = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
            &self.last_frame,
            self.width,
            self.height,
        );
        ViewportPresentation {
            surface: self.presentation_surface(),
            image: Image::from_rgba8(pixels),
            overlay: self.authoring_overlay_image(),
        }
    }

    fn presentation_surface(&self) -> ViewportPresentationSurface {
        let (kind, overlay_plane) = match self.current_surface {
            RenderSurface::Editor => (
                ViewportSurfaceKind::EditorWorld,
                ViewportOverlayPlane::Separate,
            ),
            RenderSurface::Runtime => (
                ViewportSurfaceKind::RuntimeGameView,
                ViewportOverlayPlane::None,
            ),
        };
        ViewportPresentationSurface::cpu_readback(
            kind,
            ViewportTextureId::new(self.target.texture.to_bits()),
            self.width,
            self.height,
            self.scale_factor,
            ViewportReadiness {
                readback_pending: self.pending_readback.is_some(),
                completed_readbacks: self.completed_readbacks,
            },
            overlay_plane,
        )
    }

    fn authoring_overlay_image(&self) -> Image {
        if self.current_surface != RenderSurface::Editor {
            return Image::default();
        }
        let frame = self.authoring_overlay_frame();
        if !frame.chunks_exact(4).any(|pixel| pixel[3] != 0) {
            return Image::default();
        }
        let buffer =
            SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&frame, self.width, self.height);
        Image::from_rgba8_premultiplied(buffer)
    }

    pub(super) fn authoring_overlay_frame(&self) -> Vec<u8> {
        let mut frame = vec![0; self.width as usize * self.height as usize * 4];
        #[cfg(feature = "editor-package-acacia-ui")]
        let protected_rect = self
            .screen_camera_authoring_preview_rect()
            .map(|(_, rect)| rect);
        #[cfg(not(feature = "editor-package-acacia-ui"))]
        let protected_rect: Option<[u32; 4]> = None;
        #[cfg(feature = "editor-package-acacia-rendering2d")]
        {
            if let Some(rect) = self.editor_2d_view_rect() {
                draw_editor_2d_grid(&mut frame, self.width, self.height, rect);
            }
            if let Some(rect) = protected_rect {
                clear_rgba_rect(&mut frame, self.width, self.height, rect);
            }
            if let Some(rect) = self.editor_2d_view_rect() {
                self.draw_2d_gizmo(&mut frame, rect);
            }
        }
        #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
        let _ = protected_rect;
        self.draw_authoring_guides(&mut frame);
        self.draw_selection_overlay(&mut frame);
        frame
    }

    pub(super) fn presentable_frame(&self) -> Vec<u8> {
        let base_frame = self.last_frame.clone();
        let mut frame = base_frame.clone();
        if self.current_surface == RenderSurface::Editor {
            #[cfg(feature = "editor-package-acacia-ui")]
            let protected_rect = self
                .screen_camera_authoring_preview_rect()
                .map(|(_, rect)| rect);
            #[cfg(not(feature = "editor-package-acacia-ui"))]
            let protected_rect: Option<[u32; 4]> = None;
            #[cfg(feature = "editor-package-acacia-rendering2d")]
            {
                if let Some(rect) = self.editor_2d_view_rect() {
                    draw_editor_2d_grid(&mut frame, self.width, self.height, rect);
                }
                if let Some(rect) = protected_rect {
                    restore_rgba_rect(&base_frame, &mut frame, self.width, self.height, rect);
                }
                if let Some(rect) = self.editor_2d_view_rect() {
                    self.draw_2d_gizmo(&mut frame, rect);
                }
            }
            #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
            if let Some(rect) = protected_rect {
                restore_rgba_rect(&base_frame, &mut frame, self.width, self.height, rect);
            }
            self.draw_authoring_guides(&mut frame);
            self.draw_selection_overlay(&mut frame);
        }
        frame
    }

    /// Wait up to `timeout` for the currently pending GPU readback, returning
    /// the accepted frame when the readback contained presentable pixels. Used
    /// by explicit captures and smoke tests; live presentation polls the same
    /// backend-independent readback path without waiting.
    pub fn wait_for_pending_readback(&mut self, timeout: Duration) -> Option<Vec<u8>> {
        if !self.gpu_ready() || self.pending_readback.is_none() {
            return None;
        }
        let deadline = std::time::Instant::now().checked_add(timeout)?;
        let completed = loop {
            let (completed, device_lost) = {
                let gpu = self
                    .app
                    .world
                    .get_resource::<GpuDevice>()
                    .expect("ready GPU state implies GpuDevice present");
                let completed =
                    poll_readback(&mut self.pending_readback, &mut self.last_frame, &gpu);
                (completed, gpu.is_device_lost())
            };
            if self.apply_device_loss(device_lost) {
                break false;
            }
            if completed {
                break true;
            }
            if self.pending_readback.is_none() || std::time::Instant::now() >= deadline {
                break false;
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        if completed {
            self.completed_readbacks += 1;
            Some(self.presentable_frame())
        } else {
            None
        }
    }
}
