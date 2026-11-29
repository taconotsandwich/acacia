//! The shader library the editor's renderers draw with, baked once by this
//! crate's build for the engine packages the editor build enables.

#![forbid(unsafe_code)]

#[cfg(feature = "acacia-rendering")]
use std::sync::Arc;

#[cfg(feature = "acacia-rendering")]
use acacia_shader::ShaderLibrary;

/// The shader library baked for every backend the editor can draw with, for
/// the engine packages this build enables.
#[cfg(feature = "acacia-rendering")]
pub fn editor_shader_library() -> Arc<ShaderLibrary> {
    Arc::new(
        ShaderLibrary::decode(include_bytes!(env!("ACACIA_EDITOR_SHADER_LIBRARY_PATH")))
            .expect("editor shader library must be a valid baked artifact"),
    )
}

#[cfg(all(test, feature = "acacia-rendering"))]
#[path = "tests/mod.rs"]
mod tests;
