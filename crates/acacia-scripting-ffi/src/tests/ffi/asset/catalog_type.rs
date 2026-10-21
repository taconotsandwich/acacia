use acacia_core::Asset;

use crate::ffi::asset::catalog::{catalog_type_matches_request, is_known_requested_type};

/// Recognising a request and being able to satisfy it are separate questions,
/// so every catalog id the managed side may ask for stays known in a build
/// without the package that would answer it.
#[test]
fn request_names_stay_known_and_rust_type_names_never_match() {
    for name in [
        "acacia.loader.bytes",
        "acacia.loader.text",
        "acacia.uitext.font",
        "acacia.node.nodeasset",
        "acacia.mesh.mesh",
        "acacia.image.texture",
        "Material",
        "acacia.shader.shader",
        "acacia.audio.audioclip",
        "acacia.audio.audioevent",
        "acacia.audio.audiosnapshot",
        "acacia.video.videoclip",
        "acacia.animation3d.animationclip3d",
        "acacia.animation3d.montage",
        "acacia.render2d.textureatlas",
        "acacia.render2d.sprite",
        "acacia.animation2d.animationclip2d",
        "acacia.material.diffusionprofile",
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
    assert!(catalog_type_matches_request(
        "acacia.uitext.font",
        "acacia.uitext.font"
    ));
    assert!(!catalog_type_matches_request(
        "acacia.loader.bytes",
        "acacia.uitext.font"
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

/// The request table copies ids that the Rust asset types declare, so every
/// entry is pinned to the const it copies. A rename that moves a `TYPE_NAME`
/// and leaves the literal behind fails here instead of silently emptying the
/// editor's asset picker.
#[test]
fn every_request_id_is_the_id_its_rust_type_declares() {
    assert_requestable::<acacia_loader::Bytes>();
    assert_requestable::<acacia_loader::Text>();
    assert_requestable::<acacia_node::NodeAsset>();

    #[cfg(feature = "acacia-rendering")]
    {
        assert_requestable::<acacia_image::Texture>();
        assert_requestable::<acacia_shader::Shader>();
    }
    #[cfg(feature = "acacia-rendering3d")]
    {
        assert_requestable::<acacia_mesh::Mesh>();
        assert_requestable::<acacia_material::DiffusionProfile>();
    }
    #[cfg(feature = "acacia-rendering2d")]
    {
        assert_requestable::<acacia_render2d::Sprite>();
        assert_requestable::<acacia_render2d::TextureAtlas>();
    }
    #[cfg(feature = "acacia-audio")]
    {
        assert_requestable::<acacia_audio::AudioClip>();
        assert_requestable::<acacia_audio::AudioEventDefinition>();
        assert_requestable::<acacia_audio::SnapshotData>();
    }
    #[cfg(feature = "acacia-video")]
    {
        assert_requestable::<acacia_video::VideoClip>();
    }
    #[cfg(feature = "acacia-animation3d")]
    {
        assert_requestable::<acacia_animation3d::AnimationClip3D>();
        assert_requestable::<acacia_animation3d::montage::Montage>();
    }
    #[cfg(feature = "acacia-animation2d")]
    {
        assert_requestable::<acacia_animation2d::AnimationClip2D>();
    }
}

/// One asset type the managed side may ask for, checked through its const so
/// the assertion cannot drift with the literal it guards.
fn assert_requestable<T: Asset>() {
    assert!(
        is_known_requested_type(T::TYPE_NAME),
        "{} is declared on a Rust asset type but is not a requestable id",
        T::TYPE_NAME
    );
    assert!(
        catalog_type_matches_request(T::TYPE_NAME, T::TYPE_NAME),
        "{} must satisfy a request for itself",
        T::TYPE_NAME
    );
}
