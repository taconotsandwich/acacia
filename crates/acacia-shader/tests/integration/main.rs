//! The crate's one integration test binary.

#[cfg(feature = "graph-authoring")]
mod graph_authoring;
mod graph_feature_boundary;
#[cfg(all(feature = "authoring", feature = "compute"))]
mod shader_phase_gate;
