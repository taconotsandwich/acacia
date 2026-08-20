use acacia_ecs::World;
use acacia_render2d::{
    active_camera2d_with_transform, viewport_rect, PixelsPerUnit, Rect2, ScreenSize,
};

pub(crate) fn active_viewport(world: &World) -> Option<Rect2> {
    let screen = world
        .get_resource::<ScreenSize>()
        .map(|screen| *screen)
        .unwrap_or_default();
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default();
    let (_, camera, transform) = active_camera2d_with_transform(world)?;
    Some(viewport_rect(&camera, transform.position, &screen, &ppu))
}

#[cfg(test)]
#[path = "tests/camera_viewport/mod.rs"]
mod tests;
