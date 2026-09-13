use super::*;

#[test]
fn model_source_extensions_classify_as_model() {
    for ext in ["fbx", "gltf", "glb", "obj"] {
        assert_eq!(
            asset_kind_for_extension(ext),
            Some("acacia.asset.model"),
            "ext {ext}"
        );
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
    assert_eq!(asset_type_for_path("assets/hero.glb"), "acacia.asset.model");
    assert_eq!(asset_type_for_path("assets/HERO.GLB"), "acacia.asset.model");
    assert_eq!(
        asset_type_for_path("assets/hero.png"),
        "acacia.image.texture"
    );
    assert_eq!(
        asset_type_for_path("assets/animation.gif"),
        "acacia.video.videoclip"
    );
    assert_eq!(
        asset_type_for_path("assets/config.acaciadata"),
        "acacia.asset.data"
    );
    assert_eq!(
        asset_type_for_path("assets/scripts/csharp/Player.cs"),
        "acacia.asset.script"
    );
    assert_eq!(
        asset_type_for_path("assets/readme.txt"),
        "acacia.loader.text"
    );
    assert_eq!(
        asset_type_for_path("assets/ui/hud.html"),
        "acacia.uicore.compileduidocument"
    );
    assert_eq!(
        asset_type_for_path("assets/data.unknown"),
        "acacia.loader.bytes"
    );
}
