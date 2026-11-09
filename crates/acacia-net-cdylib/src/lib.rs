//! Thin C ABI facade crate for `acacia-net`.
//!
//! The runtime library depends on `acacia-net` for symbols and re-exports the
//! public surface without altering names or feature layout.

#![forbid(unsafe_code)]

pub use acacia_net::*;

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
