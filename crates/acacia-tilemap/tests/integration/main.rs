//! The crate's one integration test binary.

#[cfg(feature = "physics-2d")]
mod collision_integration;
#[cfg(feature = "physics-2d")]
mod collision_invalidation;
#[cfg(feature = "render")]
mod end_to_end;
#[cfg(feature = "ffi")]
mod ffi;
#[cfg(all(feature = "physics-2d", not(feature = "render")))]
mod headless_asset_server;
#[cfg(feature = "ffi")]
mod property;
#[cfg(feature = "shader-authoring")]
mod shader_parse;
#[cfg(feature = "ffi")]
mod slot;
#[cfg(all(feature = "tilemap3d", feature = "authoring"))]
mod tilemap3d;
#[cfg(feature = "physics-3d")]
mod tilemap3d_collision;
#[cfg(all(feature = "ffi", feature = "tilemap3d"))]
mod tilemap3d_ffi;
