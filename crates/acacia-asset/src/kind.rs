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

pub fn asset_type_for_path(path: &str) -> &'static str {
    let path = path.split_once('#').map(|(path, _)| path).unwrap_or(path);
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if let Some(kind) = asset_kind_for_extension(&ext) {
        return kind;
    }
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "tga" | "bmp" | "hdr" | "exr" | "webp" | "gif" | "tif"
        | "tiff" => "Texture",
        "wav" | "ogg" | "mp3" | "flac" => "AudioClip",
        "mp4" | "webm" | "mov" | "mkv" | "avi" => "VideoClip",
        "wgsl" => "Shader",
        "acmorph" | "morph" => "MorphTargetData",
        "acacia" => "Node",
        "acaciadata" => "Data",
        "cs" => "Script",
        "txt" | "json" | "toml" | "yaml" => "TextAsset",
        "html" => "UIDocument",
        "css" => "CSS",
        _ => "BinaryAsset",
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

    #[test]
    fn paths_map_to_canonical_asset_types() {
        assert_eq!(asset_type_for_path("assets/hero.glb"), "Model");
        assert_eq!(asset_type_for_path("assets/HERO.GLB"), "Model");
        assert_eq!(asset_type_for_path("assets/hero.png"), "Texture");
        assert_eq!(asset_type_for_path("assets/config.acaciadata"), "Data");
        assert_eq!(asset_type_for_path("assets/scripts/Player.cs"), "Script");
        assert_eq!(asset_type_for_path("assets/readme.txt"), "TextAsset");
        assert_eq!(asset_type_for_path("assets/ui/hud.html"), "UIDocument");
        assert_eq!(asset_type_for_path("assets/data.unknown"), "BinaryAsset");
    }
}
