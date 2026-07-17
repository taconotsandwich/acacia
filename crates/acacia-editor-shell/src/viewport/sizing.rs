use acacia_gpu::TextureStore;

use super::display::{create_frame_target, sanitize_scale_factor, sync_display_resources};
use super::readback::{contain_rgba_nearest, opaque_black};
use super::{ScreenCameraPreviewTarget, ViewportRenderer};

impl ViewportRenderer {
    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn scale_factor(&self) -> f64 {
        self.scale_factor
    }

    pub fn set_screen_camera_preview_target(
        &mut self,
        width: u32,
        height: u32,
        scale_factor: f64,
    ) -> bool {
        let target = ScreenCameraPreviewTarget::new(width, height, scale_factor);
        let changed = self.screen_camera_preview_target != Some(target);
        self.screen_camera_preview_target = Some(target);
        changed
    }

    pub fn clear_screen_camera_preview_target(&mut self) -> bool {
        let changed = self.screen_camera_preview_target.is_some();
        self.screen_camera_preview_target = None;
        changed
    }

    /// Recreate the frame target at a new size. The render pipeline derives its
    /// viewport from the frame target each frame, so no separate graph resize is
    /// needed.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.resize_with_scale(width, height, 1.0);
    }

    pub fn resize_display(&mut self, width: u32, height: u32, scale_factor: f64) {
        self.resize_with_scale(width, height, scale_factor);
    }

    fn resize_with_scale(&mut self, width: u32, height: u32, scale_factor: f64) {
        let width = width.max(1);
        let height = height.max(1);
        let scale_factor = sanitize_scale_factor(scale_factor);
        if width == self.width && height == self.height && scale_factor == self.scale_factor {
            sync_display_resources(&mut self.app.world, width, height, scale_factor);
            return;
        }

        let size_changed = width != self.width || height != self.height;
        self.scale_factor = scale_factor;
        sync_display_resources(&mut self.app.world, width, height, scale_factor);
        if !size_changed {
            return;
        }

        // Release the store's owner without explicitly destroying the texture.
        // Slint may still hold a clone until it presents the replacement image.
        if let Some(textures) = self.app.world.get_resource_mut::<TextureStore>() {
            let _ = textures.release(self.target.texture);
        }

        let previous = std::mem::take(&mut self.last_frame);
        let previous_width = self.width;
        let previous_height = self.height;

        self.width = width;
        self.height = height;
        self.target = create_frame_target(&mut self.app.world, width, height);
        self.last_frame =
            contain_rgba_nearest(&previous, previous_width, previous_height, width, height)
                .unwrap_or_else(|| opaque_black(width, height));
        self.pending_readback = None;
    }
}
