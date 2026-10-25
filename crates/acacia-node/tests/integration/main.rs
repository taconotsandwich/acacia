//! The crate's one integration test binary.

mod dimension_boundary;
#[cfg(feature = "authoring")]
mod phase_gate;
#[cfg(all(feature = "scripting", feature = "dimension-2d"))]
mod rust_scripting_boundary;
#[cfg(feature = "authoring")]
mod transform_2d_node;

#[cfg(feature = "script-spawn")]
mod script_spawn;
