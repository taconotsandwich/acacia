#[cfg(any(
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-physics2d"
))]
#[path = "viewport_world/app.rs"]
mod app;
#[cfg(any(
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d"
))]
#[path = "viewport_world/navigation.rs"]
mod navigation;
#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    any(
        feature = "editor-package-acacia-animation2d",
        feature = "editor-package-acacia-terrain2d"
    )
))]
#[path = "viewport_world/render2d.rs"]
mod render2d;
#[cfg(feature = "editor-package-acacia-tilemap")]
#[path = "viewport_world/tilemap.rs"]
mod tilemap;
#[cfg(feature = "editor-package-acacia-tilemap3d")]
#[path = "viewport_world/tilemap3d.rs"]
mod tilemap3d;
#[path = "viewport_world/ui.rs"]
mod ui;
#[cfg(feature = "editor-package-acacia-video")]
#[path = "viewport_world/video.rs"]
mod video;
