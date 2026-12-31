//! 2D lighting viewport and activation resources.

use acacia_ecs::Resource;

/// Marker resource inserted by `LightPlugin2D`.
///
/// The sprite render feature reads for this resource in its own `build()` to
/// decide whether to enable the normal-map MRT second attachment (Phase 3).
/// If the resource is absent the sprite pass writes a single color target as
/// normal and the `light2d` render pass is never added to the graph.
#[derive(Debug, Default)]
pub struct LightActive2D;

impl Resource for LightActive2D {}

/// Per-frame camera viewport data written by the sprite frame-prep system and
/// read by `prepare_lights_2d` for point-light CPU culling and by the light2d
/// render feature for GPU world-position reconstruction.
///
/// `acacia-render2d` depends on `acacia-light2d`, so this resource lives here
/// (upstream) and is written there (downstream). When `LightActive2D` is not
/// in the world the sprite prep system skips writing it. When no `Camera2D`
/// exists `prepare_lights_2d` falls back to "include all point lights" rather
/// than reading this resource.
#[derive(Debug, Clone, Copy, Default)]
pub struct LightViewport2D {
    /// World-space viewport bounds: [min.x, min.y, max.x, max.y].
    ///
    /// Used by `prepare_lights_2d` to cull point lights whose bounding circles
    /// don't intersect the expanded viewport.
    pub world_rect: [f32; 4],
    /// Camera world position and half-extents, [cam_x, cam_y, half_w, half_h]:
    /// the world the camera's viewport shows.
    pub cam_uniform: [f32; 4],
    /// The part of its target the camera's viewport covers.
    pub viewport: acacia_render::CameraViewport,
    /// Exact pixel rectangle of the camera's active viewport when integer
    /// letterboxing or framing resolves pixel bounds directly.
    pub viewport_pixels: Option<acacia_render::CameraViewportPixels>,
    /// World art-pixel grid parameters: `[origin_x, origin_y, snap_step, dither_step]`.
    ///
    /// When `snap_step > 0.0`, the lighting pass quantizes fragment world
    /// positions to art-pixel centers spaced by `snap_step` from
    /// `(origin_x, origin_y)`. When `dither_step > 0.0`, ordered dithering
    /// anchors its cells to `floor(frag_world / dither_step)`.
    pub pixel_grid: [f32; 4],
}

impl LightViewport2D {
    /// The uniform the light2d fragment shader reconstructs each fragment's
    /// world position with, for a pass whose UVs span `rect`, a pixel rect on
    /// the camera's `target_width` x `target_height` target:
    /// ```wgsl
    /// let world_x = cam_uniform.x + (uv.x * 2.0 - 1.0) * cam_uniform.z;
    /// let world_y = cam_uniform.y + (1.0 - uv.y * 2.0) * cam_uniform.w;
    /// ```
    pub fn uniform_over(&self, target_width: u32, target_height: u32, rect: (u32, u32, u32, u32)) -> [f32; 4] {
        let target_width = target_width.max(1);
        let target_height = target_height.max(1);
        let camera = match self.viewport_pixels {
            Some(px) => {
                let x = px.x.min(target_width - 1);
                let y = px.y.min(target_height - 1);
                let width = px.width.max(1).min(target_width - x);
                let height = px.height.max(1).min(target_height - y);
                acacia_render::CameraViewportPixels { x, y, width, height }
            }
            None => acacia_render::engine::viewport_pixel_rect(self.viewport, target_width, target_height),
        };
        let [x, y, half_width, half_height] = self.cam_uniform;
        let (width, height) = (camera.width.max(1) as f32, camera.height.max(1) as f32);
        let (rect_x, rect_y, rect_width, rect_height) = (rect.0 as f32, rect.1 as f32, rect.2 as f32, rect.3 as f32);
        // How far the middle of `rect` sits from the middle of the camera's
        // viewport, in pixels, down the target.
        let offset_x = rect_x + rect_width * 0.5 - (camera.x as f32 + width * 0.5);
        let offset_y = rect_y + rect_height * 0.5 - (camera.y as f32 + height * 0.5);
        [
            x + 2.0 * half_width * offset_x / width,
            y - 2.0 * half_height * offset_y / height,
            half_width * rect_width / width,
            half_height * rect_height / height,
        ]
    }
}

impl Resource for LightViewport2D {}
