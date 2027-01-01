use acacia_core::Rect;
use acacia_core::engine::ToGlam;
use acacia_ecs::World;
use acacia_render2d::{Render2DSettings, RenderCamera2D, camera_2d_target_size, viewport_rect};

/// The world rect `camera` sees.
pub(crate) fn camera_viewport(world: &World, camera: &RenderCamera2D) -> Rect {
    let screen = camera_2d_target_size(world, &camera.camera);
    let settings = Render2DSettings::from_world(world);
    viewport_rect(
        &camera.camera,
        camera.transform.position().to_glam(),
        &screen,
        &settings,
    )
}

#[cfg(test)]
#[path = "tests/camera_viewport/mod.rs"]
mod tests;
