//! The crate's one integration test binary.

mod command_help;

mod baseline_all;

#[path = "../../src/tests/support.rs"]
mod test_support;

#[cfg(unix)]
mod concurrency;
