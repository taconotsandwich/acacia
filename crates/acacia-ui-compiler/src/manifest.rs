//! Assembling the authoring manifest a build compiles against.

use acacia_ui_api::{
    merge_authoring_fragments, UiAuthoringFragment, UiAuthoringManifest, UiAuthoringMergeError,
};
use acacia_ui_core::authoring::core_authoring_fragment;
use acacia_ui_style::style_authoring_fragment;

/// The committed description of the engine's own authoring surface.
pub const AUTHORING_MANIFEST_PATH: &str = "authoring/manifest.txt";

/// Assemble the manifest for a build that selected `packages`.
///
/// The engine's own fragments are always present; a package contributes its
/// fragment only when the build selected it, which is what makes a document
/// that uses a package element fail to compile without it. This is the only
/// assembly in the engine: the compiler, the editor, and the language surfaces
/// all read the manifest it returns.
pub fn assemble_authoring_manifest(
    packages: &[UiAuthoringFragment],
) -> Result<UiAuthoringManifest, UiAuthoringMergeError> {
    let mut fragments = Vec::with_capacity(packages.len() + 2);
    fragments.push(core_authoring_fragment());
    fragments.push(style_authoring_fragment());
    fragments.extend_from_slice(packages);
    merge_authoring_fragments(&fragments)
}

#[cfg(test)]
#[path = "tests/manifest/mod.rs"]
mod tests;
