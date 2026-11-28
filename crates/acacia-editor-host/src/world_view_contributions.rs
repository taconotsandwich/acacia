#[cfg(feature = "editor-package-acacia-navigation3d")]
#[path = "viewport/navigation_overlay.rs"]
mod navigation_overlay;
#[path = "viewport/profiler.rs"]
mod profiler;

#[cfg(test)]
#[path = "tests/viewport/mod.rs"]
mod tests;
