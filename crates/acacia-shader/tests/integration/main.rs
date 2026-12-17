//! The crate's one integration test binary.

#[cfg(feature = "graph-authoring")]
mod graph_authoring;
#[cfg(all(feature = "authoring", feature = "compute"))]
mod shader_phase_gate;
