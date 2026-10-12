//! Thin C ABI facade crate for `acacia-http`.
//!
//! The wrapper forwards `acacia-http` exports unchanged so native loaders see
//! the stable `libacacia_http` filename.

pub use acacia_http::*;

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
