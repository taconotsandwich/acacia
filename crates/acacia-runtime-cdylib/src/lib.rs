//! Thin C ABI facade crate for `acacia-runtime`.
//!
//! This crate forwards `acacia-runtime` directly so the exported dynamic
//! library filename stays stable at `acacia_runtime`.

pub use acacia_runtime::*;

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
