use super::*;

fn parse_release(toml: &str) -> Result<BuildReleaseSection, toml::de::Error> {
    toml::from_str(toml)
}

fn parse_features(toml: &str) -> Result<BuildFeaturesSection, toml::de::Error> {
    toml::from_str(toml)
}

fn parse_host(toml: &str) -> Result<BuildHostSection, toml::de::Error> {
    toml::from_str(toml)
}

#[test]
fn release_defaults_match_the_size_tuned_shipping_profile() {
    let release = parse_release("").unwrap();
    assert_eq!(release.opt_level, OptLevel::S);
    assert_eq!(release.lto, Lto::Fat);
    assert_eq!(release.strip, StripMode::Symbols);
    assert_eq!(release.panic, None);
    assert_eq!(release.panic_strategy(), PanicStrategy::Unwind);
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
    assert_eq!(release.panic, Some(PanicStrategy::Abort));
    assert!(release.build_std);
    assert!(release.panic_immediate_abort);
    assert!(release.optimize_for_size);
    assert_eq!(release.toolchain.as_deref(), Some("nightly"));
    assert_eq!(release.pack_compression, PackCompression::Lz4);
}

#[test]
fn release_panic_is_unset_until_written() {
    let unset = parse_release("").unwrap();
    assert_eq!(unset.panic, None);
    assert_eq!(unset.panic_strategy(), PanicStrategy::Unwind);

    let explicit = parse_release("panic = \"unwind\"").unwrap();
    assert_eq!(explicit.panic, Some(PanicStrategy::Unwind));
    assert_eq!(explicit.panic_strategy(), PanicStrategy::Unwind);
}

#[test]
fn host_profile_defaults_to_the_std_kind() {
    let host = parse_host(
        r#"
[desktop]
target = "x86_64-unknown-linux-gnu"
"#,
    )
    .unwrap();
    let profile = &host.profiles["desktop"];
    assert_eq!(profile.kind, BuildHostKind::Std);
    assert!(!profile.kind.is_no_std());
    assert_eq!(profile.kind.as_str(), "std");
    assert_eq!(profile.heap_bytes, None);
    assert_eq!(profile.heap_bytes_or_default(), DEFAULT_BARE_HEAP_BYTES);
}

#[test]
fn host_profile_parses_kind_target_and_heap_bytes() {
    let host = parse_host(
        r#"
[handheld]
kind = "no-std"
target = "aarch64-unknown-none"
heap_bytes = 4194304
"#,
    )
    .unwrap();
    let profile = &host.profiles["handheld"];
    assert_eq!(profile.kind, BuildHostKind::NoStd);
    assert!(profile.kind.is_no_std());
    assert_eq!(profile.kind.as_str(), "no-std");
    assert_eq!(profile.target.as_deref(), Some("aarch64-unknown-none"));
    assert_eq!(profile.heap_bytes, Some(4 * 1024 * 1024));
    assert_eq!(profile.heap_bytes_or_default(), 4 * 1024 * 1024);
}

#[test]
fn std_host_profile_rejects_heap_bytes() {
    let error = parse_host(
        r#"
[desktop]
kind = "std"
heap_bytes = 4096
"#,
    )
    .unwrap_err();
    assert_eq!(
        error.message(),
        "host profile 'desktop' is std and does not take heap_bytes; the field sizes the bare no_std arena"
    );
}

#[test]
fn host_rejects_unknown_kind_tokens() {
    for kind in ["nostd", "no_std"] {
        let toml = format!("[handheld]\nkind = \"{kind}\"\n");
        assert!(parse_host(&toml).is_err(), "{kind}");
    }
}

#[test]
fn host_profile_rejects_unknown_keys() {
    let error = parse_host(
        r#"
[handheld]
kind = "no-std"
heap_size = 8388608
"#,
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("unknown field `heap_size`"), "{error}");
}

#[test]
fn host_rejects_the_reserved_profile_names() {
    for (name, toml) in [("std", "[std]\n"), ("default", "[default]\n")] {
        let error = parse_host(toml).unwrap_err().to_string();
        assert!(
            error.contains(&format!("host profile name '{name}' is reserved")),
            "{error}"
        );
    }
}

#[test]
fn host_rejects_invalid_profile_names() {
    for name in ["", "UPPER", "-leading", "trailing-", "double--dash"] {
        let toml = format!("[\"{name}\"]\n");
        let error = parse_host(&toml).unwrap_err().to_string();
        assert!(
            error.contains("expected a non-empty kebab-case identifier"),
            "{name}: {error}"
        );
    }
}

#[test]
fn host_default_must_name_a_declared_profile() {
    let error = parse_host("default = \"missing\"\n")
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("default host profile 'missing' is not declared"),
        "{error}"
    );
}

#[test]
fn host_select_prefers_the_flag_over_the_manifest_default() {
    let host = parse_host(
        r#"
default = "desktop"

[desktop]

[handheld]
kind = "no-std"
"#,
    )
    .unwrap();
    let HostSelection::Profile(name, profile) = host.select(Some("handheld")).unwrap() else {
        panic!("expected the flag-selected profile");
    };
    assert_eq!(name, "handheld");
    assert_eq!(profile.kind, BuildHostKind::NoStd);
}

#[test]
fn host_select_falls_back_to_the_builtin_std_host() {
    let host = BuildHostSection::default();
    assert_eq!(host.select(None), Ok(HostSelection::Std));

    let builtin_default = parse_host("default = \"std\"\n").unwrap();
    assert_eq!(builtin_default.select(None), Ok(HostSelection::Std));
    assert_eq!(builtin_default.select(Some("std")), Ok(HostSelection::Std));
}

#[test]
fn host_select_rejects_unknown_names_listing_declared_ones() {
    let host = parse_host(
        r#"
[zeta]

[alpha]
"#,
    )
    .unwrap();
    assert_eq!(
        host.select(Some("missing")).unwrap_err(),
        "unknown host profile 'missing'; declared profiles: alpha, zeta (or the builtin 'std')"
    );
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
    assert!(features.parallel);
    assert!(features.input_maps);
    assert!(features.lockfree_handles);
    assert!(features.concurrent_assets);
    assert!(features.audio_vorbis);
    assert!(features.audio_wav);
    assert!(
        features.audio_flac
            && features.audio_mp3
            && features.audio_opus
            && features.audio_qoa
            && features.audio_convolution
            && features.audio_analysis
    );
    assert!(features.audio_web_worklet);
    assert!(!features.audio_hrtf);
    assert!(!features.audio_asio);
    assert!(!features.audio_jack);
    assert!(!features.audio_pipewire);
    assert!(!features.audio_pulseaudio);
    // Unset, not false: the build derives this one from the content it packs.
    assert_eq!(features.node_references, None);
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
parallel = false
input_maps = false
lockfree_handles = false
concurrent_assets = false
audio_vorbis = false
audio_wav = false
audio_flac = false
audio_mp3 = false
audio_opus = false
audio_qoa = false
audio_convolution = false
audio_analysis = false
audio_web_worklet = true
audio_hrtf = true
audio_asio = true
audio_jack = true
audio_pipewire = true
audio_pulseaudio = true
node_references = false
tracing_level = "warn"
"#,
    )
    .unwrap();
    assert!(!features.async_loading);
    assert!(!features.runtime_codecs);
    assert!(!features.gamepad);
    assert!(!features.hot_reload);
    assert!(!features.submit_validation);
    assert!(!features.parallel);
    assert!(!features.input_maps);
    assert!(!features.lockfree_handles);
    assert!(!features.concurrent_assets);
    assert!(!features.audio_vorbis);
    assert!(!features.audio_wav);
    assert!(
        !features.audio_flac
            && !features.audio_mp3
            && !features.audio_opus
            && !features.audio_qoa
            && !features.audio_convolution
            && !features.audio_analysis
    );
    assert!(features.audio_web_worklet);
    assert!(features.audio_hrtf);
    assert!(features.audio_asio);
    assert!(features.audio_jack);
    assert!(features.audio_pipewire);
    assert!(features.audio_pulseaudio);
    assert_eq!(features.node_references, Some(false));
    assert_eq!(features.tracing_level, TracingLevel::Warn);
}

#[test]
fn features_rejects_unknown_levels_and_keys() {
    assert!(parse_features("tracing_level = \"verbose\"").is_err());
    assert!(parse_features("codecs = false").is_err());
}
