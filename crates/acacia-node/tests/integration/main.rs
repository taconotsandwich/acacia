//! The crate's one integration test binary.

mod dimension_boundary;
#[cfg(feature = "authoring")]
mod phase_gate;
#[cfg(all(feature = "scripting", feature = "dimension-2d"))]
mod rust_scripting_boundary;
#[cfg(feature = "authoring")]
mod transform2d_node;
