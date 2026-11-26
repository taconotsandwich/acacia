//! The crate's one integration test binary.

#[cfg(feature = "physics-2d")]
mod collision_invalidation;
#[cfg(feature = "render")]
mod end_to_end;
#[cfg(all(feature = "physics-2d", not(feature = "render")))]
mod headless_asset_server;
#[cfg(all(feature = "ffi", feature = "tilemap3d"))]
mod property;
#[cfg(feature = "shader-authoring")]
mod shader_parse;
#[cfg(all(feature = "ffi", feature = "tilemap3d"))]
mod slot;
#[cfg(all(feature = "tilemap3d", feature = "authoring"))]
mod tilemap3d;
#[cfg(all(feature = "ffi", feature = "tilemap3d"))]
mod tilemap3d_ffi;
