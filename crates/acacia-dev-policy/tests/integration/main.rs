//! The crate's one integration test binary.

mod dependency_contract;
#[cfg(unix)]
mod require_produced;
#[cfg(unix)]
mod run_steps;
