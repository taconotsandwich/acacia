//! Integration test harness for cross-package physics and navigation suites.

#[cfg(all(feature = "acacia-animation3d", feature = "acacia-physics3d"))]
mod animation_physics3d;
#[cfg(all(feature = "acacia-audio", feature = "acacia-physics2d", feature = "acacia-physics3d"))]
mod audio_geometry;
#[cfg(all(feature = "acacia-audio", feature = "acacia-physics2d", feature = "acacia-physics3d"))]
mod audio_surfaces;
#[cfg(all(
    feature = "acacia-navigation2d",
    feature = "acacia-physics2d",
    feature = "acacia-tilemap"
))]
mod navigation2d_physics2d;
#[cfg(all(feature = "acacia-navigation2d", feature = "acacia-navigation3d"))]
mod navigation_dimensions;
#[cfg(all(feature = "acacia-physics2d", feature = "acacia-physics3d"))]
mod physics2d3d_parallel;
#[cfg(all(feature = "acacia-terrain2d", feature = "acacia-physics2d"))]
mod terrain2d_physics2d;
#[cfg(all(feature = "acacia-tilemap3d", feature = "acacia-physics3d"))]
mod tilemap3d_physics3d;
#[cfg(all(feature = "acacia-tilemap", feature = "acacia-physics2d"))]
mod tilemap_physics2d;
#[cfg(all(feature = "acacia-water", feature = "acacia-physics3d"))]
mod water_physics3d;
