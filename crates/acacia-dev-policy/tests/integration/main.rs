//! The crate's one integration test binary.

mod dependency_contract;
mod line_endings;
#[cfg(unix)]
mod require_produced;
#[cfg(unix)]
mod run_steps;
