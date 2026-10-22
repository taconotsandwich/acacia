//! The crate's one integration test binary.

#[cfg(feature = "source")]
mod directory_loader;
#[cfg(all(feature = "authoring", feature = "terrain3d"))]
mod end_to_end;
#[cfg(all(feature = "authoring", feature = "terrain3d"))]
mod end_to_end_asset_io;
#[cfg(all(feature = "ffi", feature = "authoring", feature = "terrain3d"))]
mod ffi;
#[cfg(all(feature = "render-3d", feature = "physics-3d"))]
mod multi_terrain;
#[cfg(all(feature = "authoring", feature = "terrain3d"))]
mod node_descriptor;
#[cfg(all(feature = "shader-authoring", feature = "render-3d"))]
mod shader_parse;
#[cfg(all(feature = "authoring", feature = "terrain3d"))]
mod streaming_asset_io;
#[cfg(all(feature = "physics-3d", feature = "terrain3d"))]
mod streaming_collider_integration;
#[cfg(all(feature = "terrain2d", feature = "authoring"))]
mod terrain2d;
#[cfg(all(feature = "terrain2d", not(feature = "render-2d")))]
mod terrain2d_assets;
#[cfg(all(feature = "terrain2d", feature = "shader-authoring"))]
mod terrain2d_shaders;
#[cfg(all(feature = "render-3d", feature = "physics-3d"))]
mod terrain_despawn_cleanup;

#[cfg(feature = "physics-2d")]
mod terrain2d_collider;

#[cfg(all(feature = "terrain2d", feature = "ffi"))]
mod terrain2d_ffi;
