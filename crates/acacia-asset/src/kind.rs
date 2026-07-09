//! Extension-based asset-kind classification shared across layers so the editor
//! FFI and the build content pipeline agree on how model source files
//! (`.fbx`/`.gltf`/`.glb`/`.obj`) are classified. Each layer keeps its own
//! table for the kinds only it cares about (textures, audio, ...); only the
//! model extensions are hoisted here, because those are the ones the two layers
//! must not disagree on.

/// Source-file extensions that import into a model. Lowercase, no leading dot.
/// `obj` is present even before its importer lands so the classification is
/// stable across the model-import work.
pub fn model_source_extensions() -> &'static [&'static str] {
    &["fbx", "gltf", "glb", "obj"]
}

/// Classify a file extension for the kinds that must agree between layers.
/// Returns the canonical kind string for model source extensions (all `"Model"`)
/// and `None` for everything else, leaving layer-specific kinds to the caller.
/// The match is case-sensitive against the lowercase [`model_source_extensions`];
/// callers that accept arbitrary-case extensions lowercase first, mirroring their
/// existing behavior.
pub fn asset_kind_for_extension(ext: &str) -> Option<&'static str> {
    if model_source_extensions().contains(&ext) {
        Some("Model")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_source_extensions_classify_as_model() {
        for ext in ["fbx", "gltf", "glb", "obj"] {
            assert_eq!(asset_kind_for_extension(ext), Some("Model"), "ext {ext}");
            assert!(model_source_extensions().contains(&ext), "ext {ext}");
        }
    }

    #[test]
    fn non_model_extensions_are_unclassified() {
        for ext in ["png", "wav", "cs", "acacia", "txt", ""] {
            assert_eq!(asset_kind_for_extension(ext), None, "ext {ext}");
        }
    }

    #[test]
    fn classification_is_case_sensitive() {
        // Callers lowercase before calling when they need case-insensitivity;
        // the helper itself matches the lowercase set only.
        assert_eq!(asset_kind_for_extension("FBX"), None);
        assert_eq!(asset_kind_for_extension("Glb"), None);
    }
}
