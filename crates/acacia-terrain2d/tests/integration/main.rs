//! The crate's one integration test binary.

#[cfg(feature = "authoring")]
mod terrain2d;
#[cfg(not(feature = "render-2d"))]
mod terrain2d_assets;
#[cfg(feature = "shader-authoring")]
mod terrain2d_shaders;
