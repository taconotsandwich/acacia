use super::*;

fn parse_release(toml: &str) -> Result<BuildReleaseSection, toml::de::Error> {
    toml::from_str(toml)
}

fn parse_features(toml: &str) -> Result<BuildFeaturesSection, toml::de::Error> {
    toml::from_str(toml)
}

#[test]
fn release_defaults_match_the_size_tuned_shipping_profile() {
    let release = parse_release("").unwrap();
    assert_eq!(release.opt_level, OptLevel::S);
    assert_eq!(release.lto, Lto::Fat);
    assert_eq!(release.strip, StripMode::Symbols);
    assert_eq!(release.panic, PanicStrategy::Unwind);
    assert!(!release.build_std);
    assert!(!release.panic_immediate_abort);
    assert!(!release.optimize_for_size);
    assert_eq!(release.toolchain, None);
    assert_eq!(release.pack_compression, PackCompression::Zstd);
    assert_eq!(release, BuildReleaseSection::default());
}

#[test]
fn release_parses_every_knob() {
    let release = parse_release(
        r#"
opt_level = 3
lto = "thin"
strip = "none"
panic = "abort"
build_std = true
panic_immediate_abort = true
optimize_for_size = true
toolchain = "nightly"
pack_compression = "lz4"
"#,
    )
    .unwrap();
    assert_eq!(release.opt_level, OptLevel::O3);
    assert_eq!(release.lto, Lto::Thin);
    assert_eq!(release.strip, StripMode::None);
    assert_eq!(release.panic, PanicStrategy::Abort);
    assert!(release.build_std);
    assert!(release.panic_immediate_abort);
    assert!(release.optimize_for_size);
    assert_eq!(release.toolchain.as_deref(), Some("nightly"));
    assert_eq!(release.pack_compression, PackCompression::Lz4);
}

#[test]
fn opt_level_accepts_cargo_integer_and_string_forms() {
    for (toml, expected) in [
        ("opt_level = 0", OptLevel::O0),
        ("opt_level = 1", OptLevel::O1),
        ("opt_level = 2", OptLevel::O2),
        ("opt_level = 3", OptLevel::O3),
        ("opt_level = \"s\"", OptLevel::S),
        ("opt_level = \"z\"", OptLevel::Z),
    ] {
        assert_eq!(parse_release(toml).unwrap().opt_level, expected, "{toml}");
    }
}

#[test]
fn opt_level_rejects_out_of_range_and_unknown_tokens() {
    for toml in ["opt_level = 4", "opt_level = -1", "opt_level = \"fast\""] {
        assert!(parse_release(toml).is_err(), "{toml}");
    }
}

#[test]
fn lto_accepts_cargo_bool_and_string_forms() {
    for (toml, expected) in [
        ("lto = false", Lto::ThinLocal),
        ("lto = true", Lto::Fat),
        ("lto = \"off\"", Lto::Off),
        ("lto = \"thin\"", Lto::Thin),
        ("lto = \"fat\"", Lto::Fat),
    ] {
        assert_eq!(parse_release(toml).unwrap().lto, expected, "{toml}");
    }
}

#[test]
fn lto_rejects_unknown_tokens() {
    for toml in ["lto = \"full\"", "lto = 1"] {
        assert!(parse_release(toml).is_err(), "{toml}");
    }
}

#[test]
fn strip_and_pack_compression_reject_unknown_tokens() {
    assert!(parse_release("strip = \"all\"").is_err());
    assert!(parse_release("panic = \"stop\"").is_err());
    assert!(parse_release("pack_compression = \"gzip\"").is_err());
}

#[test]
fn build_std_rejects_non_bool_values() {
    assert!(parse_release("build_std = \"yes\"").is_err());
}

#[test]
fn build_std_size_knobs_reject_non_bool_values() {
    assert!(parse_release("panic_immediate_abort = \"yes\"").is_err());
    assert!(parse_release("optimize_for_size = 1").is_err());
}

#[test]
fn build_std_toolchain_rejects_non_string_values() {
    assert!(parse_release("toolchain = 1").is_err());
}

#[test]
fn release_rejects_unknown_keys() {
    assert!(parse_release("codegen_units = 1").is_err());
}

#[test]
fn release_toml_value_rendering_matches_cargo_syntax() {
    assert_eq!(OptLevel::S.as_toml_value(), "\"s\"");
    assert_eq!(OptLevel::O3.as_toml_value(), "3");
    assert_eq!(Lto::Fat.as_toml_value(), "\"fat\"");
    assert_eq!(Lto::ThinLocal.as_toml_value(), "false");
    assert_eq!(Lto::ThinLocal.as_cargo_str(), "false");
    assert_eq!(StripMode::Symbols.as_cargo_str(), "symbols");
    assert_eq!(PanicStrategy::Unwind.as_cargo_str(), "unwind");
}

#[test]
fn features_defaults_keep_current_behavior() {
    let features = parse_features("").unwrap();
    assert!(features.async_loading);
    assert!(features.runtime_codecs);
    assert!(features.gamepad);
    assert!(features.hot_reload);
    assert!(features.submit_validation);
    assert_eq!(features.tracing_level, TracingLevel::Trace);
    assert_eq!(features, BuildFeaturesSection::default());
}

#[test]
fn features_parses_every_knob() {
    let features = parse_features(
        r#"
async_loading = false
runtime_codecs = false
gamepad = false
hot_reload = false
submit_validation = false
tracing_level = "warn"
"#,
    )
    .unwrap();
    assert!(!features.async_loading);
    assert!(!features.runtime_codecs);
    assert!(!features.gamepad);
    assert!(!features.hot_reload);
    assert!(!features.submit_validation);
    assert_eq!(features.tracing_level, TracingLevel::Warn);
}

#[test]
fn features_rejects_unknown_levels_and_keys() {
    assert!(parse_features("tracing_level = \"verbose\"").is_err());
    assert!(parse_features("codecs = false").is_err());
}
