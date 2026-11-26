//! Thin C ABI facade crate for `acacia-editor`.
//!
//! The wrapper re-exports the editor parent crate so managed hosts can load
//! `libacacia_editor` from a stable filename.

#![forbid(unsafe_code)]

pub use acacia_editor::*;

// Links the package editors so their route handlers reach the editor's tables.
#[cfg(feature = "editor-package-acacia-terrain2d")]
extern crate acacia_terrain_editor;
#[cfg(feature = "editor-package-acacia-tilemap3d")]
extern crate acacia_tilemap_editor;

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
