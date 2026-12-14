extern crate acacia_rendering3d_editor;

mod camera_status;
#[cfg(feature = "project-tests")]
mod runtime_editor_capture;
#[cfg(feature = "tweening")]
mod tween_preview;
#[cfg(feature = "world-view")]
mod world_view_rendering_post;
#[cfg(feature = "world-view")]
mod world_view_rendering_rendering3d;
#[cfg(all(feature = "world-view", feature = "tweening"))]
mod world_view_tweening_rendering3d;

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        #[cfg(feature = "world-view")]
        acacia_rendering_editor::register(registry);
        acacia_rendering3d_editor::register(registry);
        #[cfg(feature = "tweening")]
        acacia_tweening_editor::register(registry);
    });
}
