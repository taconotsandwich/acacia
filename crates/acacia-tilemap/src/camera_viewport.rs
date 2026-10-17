use acacia_ecs::World;
use acacia_render2d::{viewport_rect, PixelsPerUnit, Rect2, RenderCamera2D, ScreenSize};

/// The world rect `camera` sees.
pub(crate) fn camera_viewport(world: &World, camera: &RenderCamera2D) -> Rect2 {
    let screen = world
        .get_resource::<ScreenSize>()
        .map(|screen| *screen)
        .unwrap_or_default();
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default();
    viewport_rect(&camera.camera, camera.transform.position, &screen, &ppu)
}

#[cfg(test)]
#[path = "tests/camera_viewport/mod.rs"]
mod tests;
