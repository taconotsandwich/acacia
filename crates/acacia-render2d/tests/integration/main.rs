//! The crate's one integration test binary.

#[cfg(feature = "ffi")]
mod ffi;
#[cfg(feature = "lighting-2d")]
mod light2d_mrt;
#[cfg(feature = "render")]
mod pipeline_registration;
#[cfg(feature = "shader-authoring")]
mod shader_parse;
