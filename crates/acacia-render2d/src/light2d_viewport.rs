//! Per-frame system that computes the active `Camera2D`'s world-space viewport
//! and writes it to `LightViewport2D` so `prepare_lights_2d` can CPU-cull
//! point lights and the light2d render feature can reconstruct world-space
//! fragment positions.
//!
//! Only does work when `LightActive2D` is in the world. Without it the system
//! returns immediately, leaving the sprite render path byte-identical to its
//! pre-Phase-4 behaviour.
//!
//! Registered into `PreRender` under the label `"PrepareLight2DViewport"`,
//! ordered before `"PrepareLights2D"`, so the viewport data is visible when
//! the light prep step runs.
//!
//! This system lives in `acacia-render2d` rather than `acacia-light2d` because
//! it reads `Camera2D`, `ScreenSize` and `PixelsPerUnit`, all owned here, and
//! `acacia-render2d` is the crate that depends on `acacia-light2d` — not the
//! other way round. The `LightViewport2D` resource it writes belongs to
//! `acacia-light2d` and is initialised to `Default` by `LightPlugin2D::build`,
//! so the system can use `Option<ResMut<LightViewport2D>>` without any
//! insert-if-absent logic.

use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::transform2d::GlobalTransform2D;
use acacia_ecs::Active;
use acacia_gpu::RenderTextureRegistry;
use acacia_light2d::{LightActive2D, LightViewport2D};

use crate::camera2d::{
    target_size, viewport_rect_from_transform, Camera2D, PixelsPerUnit, ScreenSize,
};
use crate::camera_selection::{select_active_camera2d, ExclusiveCamera2D};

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
/// - No entity has both `Camera2D` and `GlobalTransform2D`.
///
/// When no camera is found the `LightViewport2D` is left unchanged from the
/// previous frame; `prepare_lights_2d` will still use whatever value is
/// present, which is correct (keeps the last valid frame's viewport).
pub fn prepare_light2d_viewport_system(
    cameras: Query<'_, (Entity, &'static Camera2D, &'static GlobalTransform2D), Active>,
    exclusive: Option<Res<'_, ExclusiveCamera2D>>,
    screen: Option<Res<'_, ScreenSize>>,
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

    let active = select_active_camera2d(
        cameras
            .iter()
            .filter(|(entity, _, _)| ExclusiveCamera2D::admits(exclusive.as_deref(), *entity))
            .map(|(entity, camera, transform)| (entity, *camera, *transform)),
    );

    let Some((_, cam, transform)) = active else {
        // No camera this frame; leave viewport at its last known value.
        return;
    };

    let screen = target_size(&cam, screen, targets.as_deref());
    let rect = viewport_rect_from_transform(&cam, &transform, &screen, &ppu);
    let cam_pos = transform.position;
    let half_w = (rect.max.x - rect.min.x) * 0.5;
    let half_h = (rect.max.y - rect.min.y) * 0.5;

    viewport.world_rect = [rect.min.x, rect.min.y, rect.max.x, rect.max.y];
    // The lighting pass samples full-target UVs, while the world pass fills
    // only the camera's pixel viewport. Express that UV mapping as an
    // equivalent full-target camera; culling keeps the actual world bounds.
    let pixels = cam.viewport().pixel_rect(screen.width, screen.height);
    let full_half_w = half_w * screen.width.max(1) as f32 / pixels.width as f32;
    let full_half_h = half_h * screen.height.max(1) as f32 / pixels.height as f32;
    let center_x = (pixels.x as f32 + pixels.width as f32 * 0.5) / screen.width.max(1) as f32;
    let center_y = (pixels.y as f32 + pixels.height as f32 * 0.5) / screen.height.max(1) as f32;
    viewport.cam_uniform = [
        cam_pos.x + (1.0 - 2.0 * center_x) * full_half_w,
        cam_pos.y + (2.0 * center_y - 1.0) * full_half_h,
        full_half_w,
        full_half_h,
    ];
}

/// Register the viewport-prep system into `PreRender` under the label
/// `"PrepareLight2DViewport"`, ordered before `"PrepareLights2D"`.
/// Called from `SpritePlugin::build`.
pub(crate) fn register_light2d_viewport_system(app: &mut acacia_app::App) {
    app.schedule.add_system_to_set(
        acacia_ecs::Phase::PreRender,
        "PrepareLight2DViewport",
        prepare_light2d_viewport_system,
    );
    app.schedule.configure_set_order(
        acacia_ecs::Phase::PreRender,
        "PrepareLight2DViewport",
        "PrepareLights2D",
    );
}

#[cfg(test)]
#[path = "tests/light2d_viewport/mod.rs"]
mod tests;
