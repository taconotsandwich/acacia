//! The crate's one integration test binary.

#[cfg(all(
    feature = "acacia-audio",
    feature = "acacia-input",
    feature = "acacia-physics3d",
    feature = "acacia-rendering3d"
))]
mod core_vertical;
#[cfg(all(feature = "acacia-physics2d", feature = "acacia-physics3d"))]
mod physics_2d_3d_parallel;
