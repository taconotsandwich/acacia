use acacia_core::Aabb2D;
use acacia_ecs::World;
use acacia_render2d::{PixelsPerUnit, RenderCamera2D, camera_2d_target_size, viewport_rect};

/// The world rect `camera` sees.
pub(crate) fn camera_viewport(world: &World, camera: &RenderCamera2D) -> Aabb2D {
    let screen = camera_2d_target_size(world, &camera.camera);
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default();
    viewport_rect(&camera.camera, camera.transform.position(), &screen, &ppu)
}

#[cfg(test)]
#[path = "tests/camera_viewport/mod.rs"]
mod tests;
