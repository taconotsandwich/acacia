#[cfg(any(
    feature = "editor-package-acacia-animation2d",
    feature = "editor-package-acacia-tilemap3d"
))]
#[path = "viewport/assets.rs"]
mod assets;
#[cfg(feature = "editor-package-acacia-navigation3d")]
#[path = "viewport/navigation_overlay.rs"]
mod navigation_overlay;
#[cfg(feature = "editor-package-acacia-tilemap3d")]
#[path = "viewport/picking3d.rs"]
mod picking3d;
#[path = "viewport/profiler.rs"]
mod profiler;
#[cfg(feature = "editor-package-acacia-animation3d")]
#[path = "viewport/world_hydration.rs"]
mod world_hydration;

#[cfg(test)]
#[path = "tests/viewport/mod.rs"]
mod tests;
