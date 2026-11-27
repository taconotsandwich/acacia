//! The shader library the editor's renderers draw with, baked once by this
//! crate's build for the engine packages the editor build enables.

#![forbid(unsafe_code)]

use std::sync::Arc;

use acacia_shader::ShaderLibrary;

/// The shader library baked for every backend the editor can draw with, for
/// the engine packages this build enables.
pub fn editor_shader_library() -> Arc<ShaderLibrary> {
    Arc::new(
        ShaderLibrary::decode(include_bytes!(env!("ACACIA_EDITOR_SHADER_LIBRARY_PATH")))
            .expect("editor shader library must be a valid baked artifact"),
    )
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
