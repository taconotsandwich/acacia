//! The crate's one integration test binary.

mod command_help;
#[cfg(unix)]
mod mutants;

#[cfg(unix)]
mod environment;
