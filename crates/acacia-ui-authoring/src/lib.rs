//! The authoring surface this build selected.
//!
//! An engine package contributes its authoring fragment only when the project
//! selected it, and the selection is the build's Cargo features. This crate
//! is where that translation happens; everything downstream reads the merged
//! manifest and never asks which packages exist.

#![forbid(unsafe_code)]

use acacia_ui_api::{UiAuthoringFragment, UiAuthoringManifest, UiAuthoringMergeError};
use acacia_ui_compiler::assemble_authoring_manifest;

/// Every package fragment this build selected, in catalog order.
pub fn selected_ui_authoring_fragments() -> Vec<UiAuthoringFragment> {
    let mut fragments = Vec::new();
    fragments.extend(video_fragment());
    fragments
}

/// The manifest a document imported by this build is compiled against.
pub fn ui_authoring_manifest() -> Result<UiAuthoringManifest, UiAuthoringMergeError> {
    assemble_authoring_manifest(&selected_ui_authoring_fragments())
}

#[cfg(feature = "acacia-video")]
fn video_fragment() -> Option<UiAuthoringFragment> {
    Some(acacia_video::video_authoring_fragment())
}

#[cfg(not(feature = "acacia-video"))]
fn video_fragment() -> Option<UiAuthoringFragment> {
    None
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
