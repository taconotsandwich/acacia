#[cfg(feature = "acacia-particles3d")]
mod vfx_depth_collision;
#[cfg(feature = "acacia-particles3d")]
mod vfx_fixture;
#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
mod vfx_parity_shared;
#[cfg(feature = "acacia-particles3d")]
mod vfx_particles;
#[cfg(feature = "acacia-particles2d")]
mod vfx_particles_2d;
