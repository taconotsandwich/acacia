use acacia_core::PackCompression;

use super::*;

#[test]
fn build_release_and_features_sections_parse_through_the_manifest() {
    let toml = r#"
[engine]
version = "0.1.0"

[build]
startup_world = "assets/worlds/main.acacia"

[build.release]
build_std = true
optimize_for_size = true
toolchain = "nightly"
pack_compression = "lz4"

[build.features]
async_loading = false
gamepad = false
submit_validation = false
audio_web_worklet = true
tracing_level = "info"
"#;
    let manifest = parse_test_manifest(toml);
    assert!(manifest.build.release.build_std);
    assert!(manifest.build.release.optimize_for_size);
    assert_eq!(manifest.build.release.toolchain.as_deref(), Some("nightly"));
    assert_eq!(manifest.build.release.pack_compression, PackCompression::Lz4);
    assert!(!manifest.build.features.async_loading);
    assert!(manifest.build.features.runtime_codecs);
    assert!(!manifest.build.features.gamepad);
    assert!(manifest.build.features.hot_reload);
    assert!(!manifest.build.features.submit_validation);
    assert!(manifest.build.features.audio_web_worklet);
    assert_eq!(manifest.build.features.tracing_level, TracingLevel::Info);
}

#[test]
fn build_host_profiles_parse_through_the_manifest() {
    let toml = r#"
[engine]
version = "0.1.0"

[build.host]
default = "handheld"

[build.host.handheld]
kind = "no-std"
target = "aarch64-unknown-none"
heap_bytes = 8388608
"#;
    let manifest = parse_test_manifest(toml);
    assert_eq!(manifest.build.host.default.as_deref(), Some("handheld"));
    let profile = &manifest.build.host.profiles["handheld"];
    assert_eq!(profile.kind, BuildHostKind::NoStd);
    assert_eq!(profile.target.as_deref(), Some("aarch64-unknown-none"));
    assert_eq!(profile.heap_bytes, Some(DEFAULT_BARE_HEAP_BYTES));
}

#[test]
fn build_host_defaults_when_absent() {
    let manifest = parse_test_manifest(
        r#"
[engine]
version = "0.1.0"
"#,
    );
    assert_eq!(manifest.build.host, BuildHostSection::default());
    assert_eq!(manifest.build.host.select(None), Ok(HostSelection::Std));
}

#[test]
fn build_sections_default_when_absent() {
    let toml = r#"
[engine]
version = "0.1.0"
"#;
    let manifest = parse_test_manifest(toml);
    assert_eq!(manifest.build.host, BuildHostSection::default());
    assert_eq!(manifest.build.release, BuildReleaseSection::default());
    assert_eq!(manifest.build.features, BuildFeaturesSection::default());
}

#[test]
fn build_release_rejects_invalid_values_through_the_manifest() {
    let toml = r#"
[engine]
version = "0.1.0"

[build.release]
opt_level = 3
"#;
    assert!(ProjectManifest::from_toml(&with_engine_packages(toml)).is_err());
}
