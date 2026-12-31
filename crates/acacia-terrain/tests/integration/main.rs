//! The crate's one integration test binary.

#[cfg(all(feature = "authoring", feature = "terrain3d"))]
mod end_to_end;
#[cfg(all(feature = "authoring", feature = "terrain3d"))]
mod end_to_end_asset_io;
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
#[cfg(feature = "terrain3d")]
mod terrain_data_loader;
#[cfg(all(feature = "render-3d", feature = "physics-3d"))]
mod terrain_despawn_cleanup;
