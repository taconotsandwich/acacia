use super::*;

#[test]
fn graphics_section_configures_adapter_selection() {
    let manifest = parse_test_manifest(
        r#"
[engine]
version = "0.1.0"

[graphics]
device_preference = "efficiency"
software_adapter = "require"

"#,
    );
    assert_eq!(
        manifest.graphics.device_preference,
        GraphicsDevicePreference::Efficiency
    );
    assert_eq!(
        manifest.graphics.software_adapter,
        GraphicsSoftwareAdapterPolicy::Require
    );
}

#[test]
fn graphics_section_rejects_removed_multi_backend_game_configuration() {
    for removed in [
        r#"
[graphics]
backends = ["wgpu", "metal"]
"#,
        r#"
[graphics]
startup_backend = "metal"
"#,
        r#"
[graphics]
backend = "metal"
"#,
        r#"
[graphics.backend]
macos = "metal"
"#,
        r#"
[graphics]
software_adapter = "allow_fallback"
"#,
        r#"
[graphics]
adapter_index = 2
"#,
    ] {
        let manifest = with_engine_packages(removed);
        assert!(matches!(
            ProjectManifest::from_toml(&manifest),
            Err(ManifestError::Parse(_))
        ));
    }
}
