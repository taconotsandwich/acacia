//! Integration tests over the crate's public API, as a dependent crate sees
//! it.

mod api_snapshot;
mod api_surface;
#[cfg(feature = "shader-authoring")]
mod downlevel_storage_buffers;
mod example_effects;
#[cfg(feature = "ffi")]
mod ffi;
mod spec;
