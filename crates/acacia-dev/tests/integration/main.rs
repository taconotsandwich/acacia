//! The crate's one integration test binary.

mod command_help;
mod dependency_contract;
#[cfg(unix)]
mod mutants;
#[cfg(unix)]
mod require_produced;
#[cfg(unix)]
mod run_steps;
