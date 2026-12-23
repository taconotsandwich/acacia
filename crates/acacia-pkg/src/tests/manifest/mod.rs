use super::*;

#[test]
fn parse_pixel_fx_example() {
    let toml_str = r#"
[package]
name = "pixel-fx"
version = "0.3.1"
description = "Retro pixel art post-processing effects"
authors = ["Studio Acacia"]
license = "MIT"
repository = "https://github.com/studio-acacia/pixel-fx"

[engine]
acacia = ">=0.2.0, <1.0.0"

[dependencies]
shader-utils = { git = "https://github.com/studio-acacia/shader-utils", tag = "v1.0.0" }

[exports]
assets = ["assets/**"]
worlds = ["node_assets/**/*.acacia"]
scripts = ["dotnet/PixelFx/**/*.cs"]
"#;
    let manifest = PackageManifest::from_toml(toml_str).unwrap();
    assert_eq!(manifest.package.name, "pixel-fx");
    assert_eq!(manifest.package.version, "0.3.1");
    assert_eq!(manifest.package.description, "Retro pixel art post-processing effects");
    assert_eq!(manifest.package.authors, vec!["Studio Acacia"]);
    assert_eq!(manifest.package.license, "MIT");
    assert_eq!(manifest.engine.as_ref().unwrap().acacia, ">=0.2.0, <1.0.0");
    assert_eq!(manifest.dependencies.len(), 1);
    assert!(manifest.dependencies.contains_key("shader-utils"));
    assert_eq!(manifest.exports.assets, vec!["assets/**"]);
    assert_eq!(manifest.exports.worlds, vec!["node_assets/**/*.acacia"]);
    assert_eq!(manifest.exports.scripts, vec!["dotnet/PixelFx/**/*.cs"]);
}

#[test]
fn missing_package_name_fails() {
    let toml_str = r#"
[package]
version = "1.0.0"
"#;
    let result = PackageManifest::from_toml(toml_str);
    assert!(
        matches!(result, Err(PkgError::ManifestParseError { ref path, .. }) if path == Path::new("package.toml")),
        "error: {result:?}"
    );
}

#[test]
fn minimal_manifest() {
    let toml_str = r#"
[package]
name = "foo"
version = "0.1.0"
"#;
    let manifest = PackageManifest::from_toml(toml_str).unwrap();
    assert_eq!(manifest.package.name, "foo");
    assert!(manifest.engine.is_none());
    assert!(manifest.dependencies.is_empty());
    assert!(manifest.exports.assets.is_empty());
}

#[test]
fn invalid_package_name_fails() {
    let toml_str = r#"
[package]
name = "bad package"
version = "0.1.0"
"#;
    let result = PackageManifest::from_toml(toml_str);
    assert!(matches!(result.unwrap_err(), PkgError::InvalidManifest { .. }));
}

#[test]
fn invalid_package_version_fails() {
    let toml_str = r#"
[package]
name = "test-pkg"
version = "latest"
"#;
    let result = PackageManifest::from_toml(toml_str);
    assert!(matches!(result.unwrap_err(), PkgError::InvalidManifest { .. }));
}

#[test]
fn unknown_manifest_fields_fail() {
    let toml_str = r#"
[package]
name = "test-pkg"
version = "0.1.0"
renamed_to = "other"
"#;
    let result = PackageManifest::from_toml(toml_str);
    assert!(matches!(result.unwrap_err(), PkgError::ManifestParseError { .. }));
}

#[test]
fn invalid_export_pattern_fails() {
    let toml_str = r#"
[package]
name = "test-pkg"
version = "0.1.0"

[exports]
assets = ["../outside/**"]
"#;
    let result = PackageManifest::from_toml(toml_str);
    assert!(matches!(result.unwrap_err(), PkgError::InvalidManifest { .. }));
}

#[test]
fn load_missing_package_toml() {
    let dir = tempfile::tempdir().unwrap();
    let result = PackageManifest::load(dir.path());
    assert!(matches!(result.unwrap_err(), PkgError::NotAPackage(_)));
}

#[test]
fn load_from_disk() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("package.toml"),
        r#"
[package]
name = "test-pkg"
version = "1.0.0"
"#,
    )
    .unwrap();
    let manifest = PackageManifest::load(dir.path()).unwrap();
    assert_eq!(manifest.package.name, "test-pkg");
}

#[test]
fn validate_package_name_reports_typed_errors() {
    assert_eq!(validate_package_name("pixel-fx_1.0"), Ok(()));
    assert_eq!(validate_package_name("  "), Err(PackageNameError::Empty));
    assert_eq!(
        validate_package_name(" foo"),
        Err(PackageNameError::SurroundingWhitespace)
    );
    assert_eq!(
        validate_package_name("bad name"),
        Err(PackageNameError::InvalidCharacters)
    );
}

#[test]
fn validate_package_name_refuses_names_that_are_not_one_plain_segment() {
    for name in [".", "..", ".hidden"] {
        assert_eq!(validate_package_name(name), Err(PackageNameError::LeadingDot), "{name}");
    }
    for name in ["../x", "/abs", "a\\b", "c:"] {
        assert_eq!(
            validate_package_name(name),
            Err(PackageNameError::InvalidCharacters),
            "{name}"
        );
    }
}

#[test]
fn validate_package_name_refuses_windows_device_names() {
    for name in [
        "CON",
        "con",
        "PRN",
        "Aux",
        "NUL",
        "nul.txt",
        "nul.tar.gz",
        "com1",
        "COM9",
        "lpt1",
        "LPT9",
    ] {
        assert_eq!(
            validate_package_name(name),
            Err(PackageNameError::ReservedDeviceName),
            "{name}"
        );
    }
}

#[test]
fn validate_package_name_accepts_names_that_only_contain_a_device_name() {
    for name in [
        "pixel-fx",
        "shader_utils",
        "ui.toolkit",
        "v1.0",
        "console",
        "nullable",
        "com10",
        "lpt",
        "auxiliary.fx",
        "my.nul",
        "a",
    ] {
        assert_eq!(validate_package_name(name), Ok(()), "{name}");
    }
}

#[test]
fn manifest_refuses_a_dependency_named_parent_directory() {
    let toml_str = r#"
[package]
name = "test-pkg"
version = "0.1.0"

[dependencies]
".." = { path = "../other" }
"#;
    let reason = match PackageManifest::from_toml(toml_str) {
        Err(PkgError::InvalidManifest { reason, .. }) => reason,
        other => panic!("{other:?}"),
    };
    assert_eq!(reason, "dependency name `..` must not start with a dot");
}
