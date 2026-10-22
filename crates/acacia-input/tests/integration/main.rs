//! The crate's one integration test binary.

#[cfg(feature = "authoring")]
mod input_phase_gate;
#[cfg(feature = "test-support")]
mod provider_conformance_feature;
mod steady_state_poll;
