use super::*;

#[test]
fn target_cache_identity_includes_platform_architecture_and_role() {
    let client = ImportTarget::standard("macos", ImportRole::Client).unwrap();
    let server = ImportTarget::standard("macos", ImportRole::Server).unwrap();
    let linux = ImportTarget::standard("linux", ImportRole::Client).unwrap();
    assert_eq!(client.cache_key(), "p5_macos-a7_aarch64-rclient-fbc-m4096");
    assert_ne!(client.cache_key(), server.cache_key());
    assert_ne!(client.cache_key(), linux.cache_key());
}

#[test]
fn target_digest_includes_import_relevant_configuration() {
    let original = ImportTarget::new(
        "macos",
        "aarch64",
        ImportRole::Client,
        TextureFormatOverride::Original,
        4_096,
    )
    .unwrap();
    let compressed = ImportTarget::standard("macos", ImportRole::Client).unwrap();
    assert_ne!(original.sha256(), compressed.sha256());
    assert_ne!(original.cache_key(), compressed.cache_key());
}

#[test]
fn role_aware_target_uses_original_textures_only_for_the_editor() {
    let editor = ImportTarget::for_role("macos", ImportRole::Editor).unwrap();
    let client = ImportTarget::for_role("macos", ImportRole::Client).unwrap();
    let server = ImportTarget::for_role("macos", ImportRole::Server).unwrap();

    assert_eq!(editor.role(), ImportRole::Editor);
    assert_eq!(editor.texture_format(), TextureFormatOverride::Original);
    assert_eq!(client.texture_format(), TextureFormatOverride::Bc);
    assert_eq!(server.texture_format(), TextureFormatOverride::Bc);

    let standard_editor = ImportTarget::standard("macos", ImportRole::Editor).unwrap();
    assert_eq!(standard_editor.texture_format(), TextureFormatOverride::Bc);
}

#[test]
fn unknown_or_malformed_targets_are_rejected() {
    assert!(ImportTarget::standard("desktop", ImportRole::Client).is_err());
    assert!(
        ImportTarget::new(
            "../macos",
            "aarch64",
            ImportRole::Client,
            TextureFormatOverride::Bc,
            4_096,
        )
        .is_err()
    );
    assert!(
        ImportTarget::new(
            "MacOS",
            "aarch64",
            ImportRole::Client,
            TextureFormatOverride::Bc,
            4_096,
        )
        .is_err()
    );
}

#[test]
fn deserialization_applies_target_validation() {
    let malformed = r#"
platform = "../macos"
architecture = "aarch64"
role = "client"
texture_format = "bc"
max_texture_size = 4096
"#;
    assert!(toml::from_str::<ImportTarget>(malformed).is_err());

    let zero_size = r#"
platform = "macos"
architecture = "aarch64"
role = "client"
texture_format = "bc"
max_texture_size = 0
"#;
    assert!(toml::from_str::<ImportTarget>(zero_size).is_err());
}

#[test]
fn cache_identity_is_length_delimited() {
    let first = ImportTarget::new(
        "a-b",
        "c",
        ImportRole::Client,
        TextureFormatOverride::Original,
        1,
    )
    .unwrap();
    let second = ImportTarget::new(
        "a",
        "b-c",
        ImportRole::Client,
        TextureFormatOverride::Original,
        1,
    )
    .unwrap();
    assert_ne!(first.cache_key(), second.cache_key());
}
