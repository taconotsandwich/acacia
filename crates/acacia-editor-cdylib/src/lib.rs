//! Thin C ABI facade crate for `acacia-editor`.
//!
//! The wrapper re-exports the editor parent crate so managed hosts can load
//! `libacacia_editor` from a stable filename.

#![forbid(unsafe_code)]

pub use acacia_editor::*;

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
