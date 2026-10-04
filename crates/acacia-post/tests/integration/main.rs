//! The crate's one integration test binary.

#[cfg(feature = "post3d")]
mod froxel_coverage_property;
mod post_2d_chain;
#[cfg(feature = "post3d")]
mod post_3d_chain;
#[cfg(feature = "shader-authoring")]
mod shader_registry;
#[cfg(feature = "post3d")]
mod ssao_kernel_property;
#[cfg(feature = "post3d")]
mod ssao_temporal_reproject;
#[cfg(feature = "post3d")]
mod ssr_ray_property;
#[cfg(feature = "post3d")]
mod ssr_temporal_reproject;
