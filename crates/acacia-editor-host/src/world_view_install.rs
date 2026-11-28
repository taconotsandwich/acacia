#[cfg(feature = "editor-package-acacia-physics2d")]
#[path = "viewport_world/app.rs"]
mod app;
#[cfg(any(
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d"
))]
#[path = "viewport_world/navigation.rs"]
mod navigation;
