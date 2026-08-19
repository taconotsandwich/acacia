use crate::ffi::asset::catalog::{catalog_type_matches_request, is_known_requested_type};

/// Recognising a request name and being able to satisfy it are separate
/// questions, so every managed name stays known in a build without the package
/// that would answer it.
#[test]
fn request_names_stay_known_and_rust_type_names_never_match() {
    for name in [
        "BinaryAsset",
        "TextAsset",
        "Mesh",
        "Texture",
        "Material",
        "ComputeShader",
        "AudioClip",
        "VideoClip",
        "AnimationClip3D",
        "Montage",
        "TextureAtlas",
        "Sprite",
        "AnimationClip2D",
    ] {
        assert!(
            is_known_requested_type(name),
            "{name} is a managed request name and must be known in every build"
        );
    }
    assert!(!is_known_requested_type("NotAnAssetType"));

    // Rust type names are not catalog ids, so a material request never matches
    // one no matter which packages are compiled in.
    for catalog_type in [
        "Material",
        "UnlitMaterial",
        "LitMaterial",
        "PbrMaterial",
        "StylizedMaterial",
        "Texture",
    ] {
        assert!(
            !catalog_type_matches_request(catalog_type, "Material"),
            "{catalog_type} is not a material catalog id and must not satisfy a Material request"
        );
    }
}

#[cfg(feature = "acacia-rendering3d")]
#[test]
fn material_request_matches_concrete_material_catalog_types() {
    assert!(catalog_type_matches_request(
        "acacia.material.unlitmaterial",
        "Material"
    ));
    assert!(catalog_type_matches_request(
        "acacia.material.pbrmaterial",
        "Material"
    ));
    assert!(catalog_type_matches_request(
        "acacia.material.stylizedmaterial",
        "Material"
    ));
}
