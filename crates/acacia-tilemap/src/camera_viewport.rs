use acacia_ecs::World;
use acacia_render2d::{
    active_render_camera2d, viewport_rect, PixelsPerUnit, Rect2, RenderCamera2D, ScreenSize,
};

pub(crate) fn active_viewport(world: &World) -> Option<Rect2> {
    let camera = active_render_camera2d(world)?;
    Some(camera_viewport(world, &camera))
}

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
