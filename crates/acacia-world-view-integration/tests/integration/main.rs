//! Cross-package World View integration test harness.

#[cfg(all(feature = "acacia-rendering2d", feature = "acacia-rendering3d"))]
mod world_view_rendering_dimensions;

#[cfg(all(feature = "acacia-rendering2d", feature = "acacia-ui"))]
mod world_view_rendering2d_ui;

#[cfg(all(feature = "acacia-tilemap", feature = "acacia-rendering3d"))]
mod world_view_tilemap_rendering3d;

#[cfg(all(feature = "acacia-rendering", feature = "acacia-rendering2d"))]
mod world_view_rendering_rendering2d;

#[cfg(all(feature = "acacia-rendering", feature = "acacia-ui"))]
mod world_view_rendering_ui;

#[cfg(all(feature = "acacia-rendering3d", feature = "acacia-ui"))]
mod world_view_rendering3d_ui;

#[cfg(all(feature = "acacia-rendering", feature = "acacia-navigation3d"))]
mod world_view_rendering_navigation3d;

#[cfg(all(feature = "acacia-rendering2d", feature = "acacia-environment3d"))]
mod world_view_rendering2d_environment3d;

#[cfg(all(feature = "acacia-rendering2d", feature = "acacia-post"))]
mod world_view_rendering2d_post;

#[cfg(all(feature = "acacia-rendering", feature = "acacia-terrain2d"))]
mod world_view_rendering_terrain2d;

#[cfg(all(feature = "acacia-rendering", feature = "acacia-terrain3d"))]
mod world_view_rendering_terrain3d;

#[cfg(all(feature = "acacia-rendering", feature = "acacia-tilemap"))]
mod world_view_rendering_tilemap;

#[cfg(all(feature = "acacia-rendering", feature = "acacia-tilemap3d"))]
mod world_view_rendering_tilemap3d;

#[cfg(all(feature = "acacia-rendering3d", feature = "acacia-animation3d"))]
mod world_view_rendering3d_animation3d;

#[allow(dead_code)]
fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|_registry| {
        #[cfg(feature = "acacia-animation3d")]
        acacia_animation3d_editor::register(_registry);
        #[cfg(feature = "acacia-environment3d")]
        acacia_environment_editor::register(_registry);
        #[cfg(feature = "acacia-navigation3d")]
        acacia_navigation3d_editor::register(_registry);
        #[cfg(feature = "acacia-navigation3d")]
        acacia_navigation_core_editor::register(_registry);
        #[cfg(feature = "acacia-rendering2d")]
        acacia_rendering2d_editor::register(_registry);
        #[cfg(feature = "acacia-rendering3d")]
        acacia_rendering3d_editor::register(_registry);
        #[cfg(feature = "acacia-rendering")]
        acacia_rendering_editor::register(_registry);
        #[cfg(feature = "acacia-terrain2d")]
        acacia_terrain2d_editor::register(_registry);
        #[cfg(feature = "acacia-terrain3d")]
        acacia_terrain3d_editor::register(_registry);
        #[cfg(feature = "acacia-tilemap")]
        acacia_tilemap2d_editor::register(_registry);
        #[cfg(feature = "acacia-tilemap3d")]
        acacia_tilemap3d_editor::register(_registry);
        #[cfg(feature = "acacia-ui")]
        acacia_ui_editor::register(_registry);
    });
}
