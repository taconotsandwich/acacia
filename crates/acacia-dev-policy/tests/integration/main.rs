//! The crate's one integration test binary.

mod architecture_docs;
mod compile_time_roots;
#[cfg(unix)]
mod coverage;
mod dependency_contract;
mod host_profile;
mod line_endings;
mod lit_2d_producers;
mod local_env;
mod local_tools;
mod lockfiles;
mod managed_native_ffi;
#[cfg(unix)]
mod profile;
#[cfg(unix)]
mod prove;
#[cfg(unix)]
mod require_produced;
#[cfg(unix)]
mod run_steps;
mod zones;
