use super::*;

fn parse_plugins(plugins: &str) -> Result<ProjectManifest, ManifestError> {
    ProjectManifest::from_toml(&with_engine_packages(&format!(
        "[project]\nname = \"test\"\n\n[native_plugins]\n{plugins}\n"
    )))
}

#[test]
fn a_library_entry_lists_a_built_library_per_target() {
    let manifest = parse_plugins(
        r#"fast-noise = { editor = true, library = {
    aarch64-apple-darwin = "plugins/fast-noise/macos-arm64/libfast_noise.dylib",
    x86_64-unknown-linux-gnu = "plugins/fast-noise/linux-x64/libfast_noise.so",
    x86_64-pc-windows-msvc = 'plugins\fast-noise\windows-x64\fast_noise.dll' } }"#,
    )
    .unwrap();
    let plugin = &manifest.native_plugins["fast-noise"];
    assert!(plugin.editor);
    assert_eq!(plugin.crate_path(), None);
    let NativePluginSource::Library(libraries) = &plugin.source else {
        panic!("expected a library entry, got {:?}", plugin.source);
    };
    assert_eq!(
        libraries["aarch64-apple-darwin"],
        "plugins/fast-noise/macos-arm64/libfast_noise.dylib"
    );
    assert_eq!(libraries.len(), 3);
}

#[test]
fn a_crate_entry_keeps_its_features() {
    let manifest =
        parse_plugins(r#"noise = { path = "plugins/noise", default-features = false, features = ["simd"] }"#).unwrap();
    let NativePluginSource::Crate { path, features } = &manifest.native_plugins["noise"].source else {
        panic!("expected a crate entry");
    };
    assert_eq!(path, "plugins/noise");
    assert!(!features.default_features);
    assert_eq!(features.features, ["simd"]);
}

#[test]
fn an_entry_sets_exactly_one_source() {
    for plugins in [
        r#"noise = {}"#,
        r#"noise = { path = "plugins/noise", library = { aarch64-apple-darwin = "libnoise.dylib" } }"#,
    ] {
        let error = parse_plugins(plugins).unwrap_err().to_string();
        assert!(error.contains("exactly one of `path`"), "{plugins}: {error}");
    }
}

#[test]
fn a_library_entry_takes_no_features() {
    for fields in [r#"features = ["simd"]"#, "default-features = false"] {
        let error = parse_plugins(&format!(
            r#"noise = {{ {fields}, library = {{ aarch64-apple-darwin = "libnoise.dylib" }} }}"#
        ))
        .unwrap_err()
        .to_string();
        assert!(error.contains("already built"), "{fields}: {error}");
    }
}

#[test]
fn unknown_fields_are_refused() {
    let error = parse_plugins(r#"noise = { path = "plugins/noise", crate = 1 }"#)
        .unwrap_err()
        .to_string();
    assert!(error.contains("unknown field `crate`"), "{error}");
}

#[test]
fn removed_importers_key_is_refused_as_an_unknown_field_naming_key_and_table() {
    for value in ["false", "true"] {
        let error = parse_plugins(&format!(r#"noise = {{ path = "plugins/noise", importers = {value} }}"#))
            .unwrap_err()
            .to_string();
        assert!(
            error.contains(
                "unknown field `importers`, expected one of `path`, `library`, `editor`, `default-features`, `features`\nin `native_plugins.noise`"
            ),
            "importers = {value}: {error}"
        );
    }
}

#[test]
fn a_library_is_named_as_its_entry_is_found() {
    let cases = [
        (
            r#"noise = { library = { aarch64-apple-darwin = "plugins/noise.dylib" } }"#,
            "must be named 'libnoise.dylib'",
        ),
        (
            r#"fast-noise = { library = { x86_64-unknown-linux-gnu = "libfast-noise.so" } }"#,
            "must be named 'libfast_noise.so'",
        ),
        (
            r#"noise = { library = { x86_64-pc-windows-msvc = "libnoise.dll" } }"#,
            "must be named 'noise.dll'",
        ),
        (
            r#"noise = { library = { aarch64-apple-ios = "libnoise.dylib" } }"#,
            "aarch64-apple-ios cannot load native plugin libraries",
        ),
        (
            r#""noise.v2" = { library = { aarch64-apple-darwin = "libnoise.v2.dylib" } }"#,
            "cannot contain '.'",
        ),
        (r#"noise = { library = {} }"#, "lists no target"),
    ];
    for (plugins, expected) in cases {
        let error = parse_plugins(plugins).unwrap_err();
        assert!(
            matches!(error, ManifestError::InvalidNativePluginLibrary { .. }),
            "{plugins}: {error}"
        );
        assert!(error.to_string().contains(expected), "{plugins}: {error}");
    }
}

#[test]
fn a_library_path_stays_inside_the_project() {
    for path in ["/opt/libnoise.dylib", "../libnoise.dylib", ""] {
        let error = parse_plugins(&format!(
            r#"noise = {{ library = {{ aarch64-apple-darwin = "{path}" }} }}"#
        ))
        .unwrap_err();
        assert!(
            matches!(
                &error,
                ManifestError::InvalidBundlePath { field, .. }
                    if field == "native_plugins.noise.library.aarch64-apple-darwin"
            ),
            "{path}: {error}"
        );
    }
}
