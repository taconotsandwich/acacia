use super::*;

#[test]
fn graphics_section_resolves_one_backend_for_each_target() {
    let manifest = parse_test_manifest(
        r#"
[engine]
version = "0.1.0"

[graphics]
device_preference = "efficiency"
software_adapter = "allow_fallback"
adapter_index = 2

[graphics.backend]
default = "wgpu"
macos = "metal"
"#,
    );
    assert_eq!(
        manifest.graphics.backend.for_target("macos"),
        GraphicsBackend::Metal
    );
    assert_eq!(
        manifest.graphics.backend.for_target("windows"),
        GraphicsBackend::Wgpu
    );
    assert_eq!(
        manifest.graphics.device_preference,
        GraphicsDevicePreference::Efficiency
    );
    assert_eq!(
        manifest.graphics.software_adapter,
        GraphicsSoftwareAdapterPolicy::AllowFallback
    );
    assert_eq!(manifest.graphics.adapter_index, Some(2));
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
    ] {
        let manifest = with_engine_packages(removed);
        assert!(matches!(
            ProjectManifest::from_toml(&manifest),
            Err(ManifestError::Parse(_))
        ));
    }
}
