use std::sync::Arc;
use std::time::Duration;

use acacia_gpu::GpuDevice;

use super::drawing::OverlayMarks;
use super::readback::poll_readback;
use super::{RenderSurface, ViewportGpuState, ViewportRenderer};
use crate::viewport_contract::AuthoringOverlay;

/// The authoring overlay a renderer painted last, with the marks it was
/// painted from.
#[derive(Default)]
pub(super) struct PaintedOverlay {
    revision: u64,
    painted: Option<(OverlayMarks, AuthoringOverlay)>,
}

impl PaintedOverlay {
    /// The overlay `marks` paint, painted again only when they differ from
    /// the marks painted last. `None` when they draw nothing.
    fn paint(&mut self, marks: OverlayMarks) -> Option<AuthoringOverlay> {
        if marks.is_empty() {
            self.painted = None;
            return None;
        }
        match &self.painted {
            Some((painted, overlay)) if *painted == marks => Some(overlay.clone()),
            _ => {
                let mut pixels = vec![0; marks.width() as usize * marks.height() as usize * 4];
                marks.paint(&mut pixels, None);
                self.revision += 1;
                let overlay = AuthoringOverlay {
                    revision: self.revision,
                    pixels: Arc::new(pixels),
                };
                self.painted = Some((marks, overlay.clone()));
                Some(overlay)
            }
        }
    }
}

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
        self.poll_pending_readback()
            .then(|| self.presentable_frame())
    }

    /// Take in the pending readback if it completed, reporting whether it
    /// did, without building a frame from it.
    pub(super) fn poll_pending_readback(&mut self) -> bool {
        if !self.gpu_ready() || self.pending_readback.is_none() {
            return false;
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
        }
        completed
    }

    /// The authoring overlay over the current frame, painted again only when
    /// what it draws changed. `None` when it draws nothing.
    pub fn authoring_overlay(&mut self) -> Option<AuthoringOverlay> {
        let marks = self.authoring_overlay_marks();
        self.painted_overlay.paint(marks)
    }

    fn authoring_overlay_marks(&self) -> OverlayMarks {
        let mut marks = OverlayMarks::new(self.width, self.height);
        // Selection guides use restored authoring transforms, so they do not
        // describe the transient pose captured by the tween preview frame.
        #[cfg(feature = "editor-package-acacia-tweening")]
        if self.tween_preview.is_some() {
            return marks;
        }
        #[cfg(feature = "editor-package-acacia-rendering2d")]
        if let Some(rect) = self.editor_2d_view_rect() {
            marks.grid_2d(rect);
        }
        #[cfg(feature = "editor-package-acacia-ui")]
        if let Some((_, rect)) = self.screen_camera_authoring_preview_rect() {
            marks.uncover(rect);
        }
        #[cfg(feature = "editor-package-acacia-rendering2d")]
        if let Some(rect) = self.editor_2d_view_rect() {
            self.draw_2d_gizmo(&mut marks, rect);
        }
        self.draw_authoring_guides(&mut marks);
        self.draw_extension_gizmos(&mut marks);
        self.draw_selection_overlay(&mut marks);
        self.draw_tool_shapes(&mut marks);
        marks
    }

    pub(super) fn presentable_frame(&self) -> Vec<u8> {
        let mut frame = self.last_frame.clone();
        if self.current_surface == RenderSurface::Editor {
            self.authoring_overlay_marks()
                .paint(&mut frame, Some(&self.last_frame));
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
