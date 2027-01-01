//! Computes a `Camera2D`'s world-space viewport and writes it to
//! `LightViewport2D` during output preparation before uploading the output's
//! 2D lights via `prepare_lights_2d`.
//!
//! Only does work when `LightActive2D` is in the world. This module lives in
//! `acacia-render2d` rather than `acacia-light2d` because it reads `Camera2D`,
//! `ScreenSize` and `PixelsPerUnit`, all owned here, and `acacia-render2d`
//! depends on `acacia-light2d` — not the other way round.

use acacia_core::engine::ToGlam;
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_light2d::{LightActive2D, LightViewport2D};

use crate::camera2d::pixel_perfect::{
    PixelScalingMode, PixelSnapMode, output_is_capture, resolve_camera_2d_projection_for_output,
};
use crate::camera2d::{Camera2D, Render2DSettings, ScreenSize};

fn light_viewport(
    camera: &Camera2D,
    transform: &WorldTransform2D,
    screen: &ScreenSize,
    settings: &Render2DSettings,
    capture: bool,
) -> LightViewport2D {
    let proj =
        resolve_camera_2d_projection_for_output(camera, transform.position().to_glam(), screen, settings, capture);
    let letterboxed = proj.active_pixels != proj.base_pixels;
    let (half_w, half_h) = proj.half_extents;
    let cam_pos = proj.center;
    let step = 1.0 / (settings.ppu.0.abs().max(f32::EPSILON) * camera.zoom().abs().max(f32::EPSILON));
    let valid_step = step.is_finite() && step > 0.0;
    let snap_active = proj.pixel_snap_mode != PixelSnapMode::None
        || (camera.scaling_mode() == PixelScalingMode::PixelPerfectViewport && camera.smooth_camera());
    let (origin_x, origin_y, snap_step) = if snap_active && valid_step {
        (cam_pos.x - half_w, cam_pos.y - half_h, step)
    } else {
        (0.0, 0.0, 0.0)
    };
    let dither_step = if valid_step { step } else { 0.0 };

    // The lighting pass maps this onto the part of the target it lights.
    LightViewport2D {
        world_rect: [
            cam_pos.x - half_w,
            cam_pos.y - half_h,
            cam_pos.x + half_w,
            cam_pos.y + half_h,
        ],
        cam_uniform: [cam_pos.x, cam_pos.y, half_w, half_h],
        viewport: proj.active_viewport,
        viewport_pixels: letterboxed.then_some(proj.active_pixels),
        pixel_grid: [origin_x, origin_y, snap_step, dither_step],
    }
}

pub(crate) fn prepare_light2d_output(world: &mut acacia_ecs::World, camera: &crate::RenderCamera2D) {
    if world.get_resource::<LightActive2D>().is_none() {
        return;
    }
    let size = crate::camera2d::camera_2d_target_size(world, &camera.camera);
    let settings = Render2DSettings::from_world(world);
    let capture = output_is_capture(world);
    let value = light_viewport(&camera.camera, &camera.transform, &size, &settings, capture);
    if let Some(mut viewport) = world.get_resource_mut::<LightViewport2D>() {
        *viewport = value;
    }
    acacia_light2d::frame_prep::prepare_lights_2d(world, Some(value));
}

#[cfg(test)]
#[path = "tests/light2d_viewport/mod.rs"]
mod tests;
