#[path = "viewport/assets.rs"]
mod assets;
#[path = "viewport/guides.rs"]
mod guides;
#[cfg(feature = "editor-package-acacia-navigation3d")]
#[path = "viewport/navigation_overlay.rs"]
mod navigation_overlay;
#[cfg(feature = "editor-package-acacia-rendering2d")]
#[path = "viewport/picking2d.rs"]
mod picking2d;
#[cfg(feature = "editor-package-acacia-rendering2d")]
#[path = "viewport/picking2d_geometry.rs"]
mod picking2d_geometry;
#[cfg(feature = "editor-package-acacia-tilemap3d")]
#[path = "viewport/picking3d.rs"]
mod picking3d;
#[path = "viewport/profiler.rs"]
mod profiler;
#[path = "viewport/screen_camera_preview.rs"]
mod screen_camera_preview;
#[cfg(any(
    feature = "editor-package-acacia-tilemap",
    feature = "editor-package-acacia-terrain2d"
))]
#[path = "viewport/surfaces.rs"]
mod surfaces;
#[path = "viewport/ui_hit_test.rs"]
mod ui_hit_test;
#[path = "viewport/ui_selection_highlight.rs"]
mod ui_selection_highlight;
#[cfg(feature = "editor-package-acacia-animation3d")]
#[path = "viewport/world_hydration.rs"]
mod world_hydration;
#[path = "viewport/world_loading.rs"]
mod world_loading;

#[cfg(test)]
#[path = "tests/viewport/mod.rs"]
mod tests;
