//! The crate's one integration test binary.

mod architecture_docs;
mod dependency_contract;
mod host_profile;
mod line_endings;
mod local_env;
mod local_tools;
mod managed_native_ffi;
#[cfg(unix)]
mod profile;
#[cfg(unix)]
mod require_produced;
#[cfg(unix)]
mod run_steps;
