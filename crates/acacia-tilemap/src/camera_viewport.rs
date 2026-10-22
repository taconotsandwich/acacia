use acacia_ecs::World;
use acacia_render2d::{camera2d_target_size, viewport_rect, PixelsPerUnit, Rect2, RenderCamera2D};

/// The world rect `camera` sees.
pub(crate) fn camera_viewport(world: &World, camera: &RenderCamera2D) -> Rect2 {
    let screen = camera2d_target_size(world, &camera.camera);
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default();
    viewport_rect(&camera.camera, camera.transform.position, &screen, &ppu)
}

#[cfg(test)]
#[path = "tests/camera_viewport/mod.rs"]
mod tests;
