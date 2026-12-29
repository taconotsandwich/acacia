//! Per-frame system that computes the active `Camera2D`'s world-space viewport
//! and writes it to `LightViewport2D` so `prepare_lights_2d` can CPU-cull
//! point lights and the light2d render feature can reconstruct world-space
//! fragment positions.
//!
//! Only does work when `LightActive2D` is in the world. Without it the system
//! returns immediately, leaving the sprite render path byte-identical to its
//! pre-Phase-4 behaviour.
//!
//! `PreRender` prepares the active view. Output preparation replaces that
//! viewport with the camera being rendered before uploading its lights.
//!
//! This system lives in `acacia-render2d` rather than `acacia-light2d` because
//! it reads `Camera2D`, `ScreenSize` and `PixelsPerUnit`, all owned here, and
//! `acacia-render2d` is the crate that depends on `acacia-light2d` — not the
//! other way round. The `LightViewport2D` resource it writes belongs to
//! `acacia-light2d` and is initialised to `Default` by `LightPlugin2D::build`,
//! so the system can use `Option<ResMut<LightViewport2D>>` without any
//! insert-if-absent logic.

use acacia_core::Entity;
use acacia_ecs::Active;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_gpu::RenderTextureRegistry;
use acacia_light2d::{LightActive2D, LightViewport2D};
use acacia_render::render_texture_asset::{AssetTargets, PREPARE_CAMERA_TARGETS_SET, resolve_camera_target_from};

use crate::camera_selection::{ExclusiveCamera2D, select_active_camera_2d};
use crate::camera2d::pixel_perfect::{
    PixelScalingMode, PixelSnapMode, output_is_capture, resolve_camera_2d_projection_for_output,
};
use crate::camera2d::{Camera2D, PixelsPerUnit, ScreenSize, target_size};

/// `PreRender` system: find the active `Camera2D`, compute its world-space
/// viewport AABB and the `cam_uniform` used by the light2d shader to
/// reconstruct per-fragment world positions, then update `LightViewport2D`.
///
/// Active camera selection: highest `Camera2D.priority` wins; ties select the
/// lowest entity index. This mirrors the sprite view selection.
///
/// No-ops when:
/// - `LightActive2D` is absent (light2d plugin not installed).
/// - `LightViewport2D` is absent (should not happen after `LightPlugin2D::build`
///   inserts the default, but guarded via `Option<ResMut>` for safety).
/// - No entity has both `Camera2D` and `WorldTransform2D`.
///
/// With no admitted camera there is no 2D lighting output to prepare.
pub fn prepare_light_2d_viewport_system(
    cameras: Query<'_, (Entity, &'static Camera2D, &'static WorldTransform2D), Active>,
    exclusive: Option<Res<'_, ExclusiveCamera2D>>,
    screen: Option<Res<'_, ScreenSize>>,
    asset_targets: Option<Res<'_, AssetTargets>>,
    targets: Option<Res<'_, RenderTextureRegistry>>,
    ppu: Option<Res<'_, PixelsPerUnit>>,
    light2d_active: Option<Res<'_, LightActive2D>>,
    mut viewport: Option<ResMut<'_, LightViewport2D>>,
) {
    if light2d_active.is_none() {
        return;
    }
    let Some(viewport) = viewport.as_mut() else {
        return;
    };

    let screen = screen.as_deref().copied().unwrap_or_default();
    let ppu = ppu.as_deref().copied().unwrap_or_default();

    let active = select_active_camera_2d(
        cameras
            .iter()
            .filter(|(entity, camera, _)| {
                ExclusiveCamera2D::admits(exclusive.as_deref(), *entity)
                    && resolve_camera_target_from(camera.target_texture(), asset_targets.as_deref(), targets.as_deref())
                        .is_ready()
            })
            .map(|(entity, camera, transform)| (entity, *camera, *transform)),
    );

    let Some((_, cam, transform)) = active else {
        // No camera this frame; leave viewport at its last known value.
        return;
    };

    let screen = target_size(&cam, screen, asset_targets.as_deref(), targets.as_deref());
    **viewport = light_viewport(&cam, &transform, &screen, &ppu, false);
}

fn light_viewport(
    camera: &Camera2D,
    transform: &WorldTransform2D,
    screen: &ScreenSize,
    ppu: &PixelsPerUnit,
    capture: bool,
) -> LightViewport2D {
    let proj = resolve_camera_2d_projection_for_output(camera, transform.position(), screen, ppu, capture);
    let letterboxed = proj.active_pixels != proj.base_pixels;
    let (half_w, half_h) = proj.half_extents;
    let cam_pos = proj.center;
    let step = 1.0 / (ppu.0.abs().max(f32::EPSILON) * camera.zoom().abs().max(f32::EPSILON));
    let valid_step = step.is_finite() && step > 0.0;
    let snap_active = camera.pixel_snap_mode() != PixelSnapMode::None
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
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .as_deref()
        .copied()
        .unwrap_or_default();
    let capture = output_is_capture(world);
    let value = light_viewport(&camera.camera, &camera.transform, &size, &ppu, capture);
    if let Some(mut viewport) = world.get_resource_mut::<LightViewport2D>() {
        *viewport = value;
    }
    acacia_light2d::frame_prep::prepare_lights_2d(world, Some(value));
}

/// Register the active-view preparation in `PreRender`.
pub(crate) fn register_light2d_viewport_system(app: &mut acacia_app::App) {
    app.schedule.add_system_to_set(
        acacia_ecs::Phase::PreRender,
        "PrepareLight2DViewport",
        prepare_light_2d_viewport_system,
    );
    app.schedule.configure_set_order(
        acacia_ecs::Phase::PreRender,
        PREPARE_CAMERA_TARGETS_SET,
        "PrepareLight2DViewport",
    );
}

#[cfg(test)]
#[path = "tests/light2d_viewport/mod.rs"]
mod tests;
