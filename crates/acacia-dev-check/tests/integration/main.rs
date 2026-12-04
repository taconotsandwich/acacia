//! The crate's one integration test binary.

mod command_help;
#[cfg(unix)]
#[path = "../../src/tests/executable.rs"]
mod executable;
#[cfg(unix)]
mod mutants;
mod profile_run;

#[cfg(unix)]
mod environment;
