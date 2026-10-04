//! The crate's one integration test binary.

#[cfg(feature = "source")]
mod directory_loader;
#[cfg(feature = "authoring")]
mod end_to_end;
#[cfg(feature = "authoring")]
mod end_to_end_asset_io;
#[cfg(all(feature = "ffi", feature = "authoring"))]
mod ffi;
#[cfg(all(feature = "runtime-render", feature = "physics-3d"))]
mod multi_terrain;
#[cfg(feature = "authoring")]
mod node_descriptor;
#[cfg(feature = "shader-authoring")]
mod shader_parse;
#[cfg(feature = "authoring")]
mod streaming_asset_io;
#[cfg(feature = "physics-3d")]
mod streaming_collider_integration;
#[cfg(all(feature = "runtime-render", feature = "physics-3d"))]
mod terrain_despawn_cleanup;
