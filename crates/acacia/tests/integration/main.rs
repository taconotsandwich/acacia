//! The crate's one integration test binary.

#[cfg(all(feature = "acacia-physics2d", feature = "acacia-physics3d"))]
mod physics_2d_3d_parallel;

#[cfg(all(feature = "acacia-audio", feature = "acacia-physics2d", feature = "acacia-physics3d"))]
mod audio_geometry;

#[cfg(all(feature = "acacia-audio", feature = "acacia-physics2d", feature = "acacia-physics3d"))]
mod audio_surfaces;

#[cfg(feature = "acacia-tweening")]
mod tween_targets;

#[cfg(all(
    feature = "authoring",
    feature = "acacia-audio",
    feature = "acacia-input",
    feature = "acacia-physics3d",
    feature = "acacia-rendering3d"
))]
mod core_vertical;
