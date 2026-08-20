#[cfg(all(
    feature = "acacia-rendering2d",
    feature = "internal-window",
    not(feature = "server")
))]
pub(super) fn sync_screen_size_from_window(world: &mut acacia_ecs::World) {
    let (width, height) = {
        let Some(window) = world.get_resource::<acacia_window::WindowState>() else {
            return;
        };
        (window.width, window.height)
    };
    if width == 0 || height == 0 {
        return;
    }
    let needs_update = world
        .get_resource::<acacia_render2d::ScreenSize>()
        .map(|s| s.width != width || s.height != height)
        .unwrap_or(true);
    if needs_update {
        world.insert_resource(acacia_render2d::ScreenSize { width, height });
    }
}
