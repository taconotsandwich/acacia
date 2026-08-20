use crate::ffi::asset::catalog::{catalog_type_matches_request, is_known_requested_type};

/// Recognising a request and being able to satisfy it are separate questions,
/// so every catalog id the managed side may ask for stays known in a build
/// without the package that would answer it.
#[test]
fn request_names_stay_known_and_rust_type_names_never_match() {
    for name in [
        "acacia.loader.bytes",
        "acacia.loader.text",
        "acacia.mesh.mesh",
        "acacia.image.texture",
        "Material",
        "acacia.shader.shader",
        "acacia.audio.audioclip",
        "acacia.video.videoclip",
        "acacia.animation3d.animationclip3d",
        "acacia.animation3d.montage",
        "acacia.render2d.textureatlas",
        "acacia.render2d.sprite",
        "acacia.animation2d.animationclip2d",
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

/// Managed asks by catalog id, so satisfying a request is plain equality with
/// no translation between a managed name and an engine name.
#[test]
fn a_catalog_id_request_is_satisfied_by_that_id_alone() {
    assert!(catalog_type_matches_request(
        "acacia.loader.text",
        "acacia.loader.text"
    ));
    assert!(!catalog_type_matches_request(
        "acacia.loader.bytes",
        "acacia.loader.text"
    ));
}

/// The managed class names the requests used to carry are not requests any
/// more, and an unrequestable name is answered `false` rather than mistaken for
/// a catalog id that happens to be spelled the same way.
#[test]
fn former_request_names_are_no_longer_known() {
    for name in [
        "BinaryAsset",
        "TextAsset",
        "Mesh",
        "Texture",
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
            !is_known_requested_type(name),
            "{name} is a managed class name, not a catalog id, and must not be requestable"
        );
        assert!(
            !catalog_type_matches_request(name, name),
            "{name} is not a catalog id and must not satisfy a request for itself"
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
