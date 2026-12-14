//! The crate's one integration test binary.

#[cfg(feature = "physics-2d")]
mod collision_invalidation;
#[cfg(feature = "render")]
mod end_to_end;
#[cfg(all(feature = "physics-2d", not(feature = "render")))]
mod headless_asset_server;
#[cfg(feature = "navigation-2d")]
mod navigation;
#[cfg(feature = "shader-authoring")]
mod shader_parse;
#[cfg(all(feature = "tilemap3d", feature = "authoring"))]
mod tilemap3d;
