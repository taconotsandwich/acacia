use super::*;

#[test]
fn defaults_to_core_development_bundle() {
    let options = BuildBundleOptions::parse(Vec::new()).unwrap();

    assert_eq!(options.selector, "core");
    assert!(!options.clean);
    assert!(!options.release);
    assert!(!options.package);
    assert!(!options.help);
    assert_eq!(options.target_platform, None);

    let release = BuildBundleOptions::parse(vec!["--release".to_string()]).unwrap();
    assert_eq!(release.selector, "core");
    assert!(release.release);

    let full = BuildBundleOptions::parse(vec!["full".to_string(), "--release".to_string()]).unwrap();
    assert_eq!(full.selector, "full");
    assert!(full.release);
}

#[test]
fn rejects_multiple_selectors_with_public_command_name() {
    let err = BuildBundleOptions::parse(vec!["full".to_string(), "ui".to_string()]).unwrap_err();
    assert!(
        matches!(err, BundleError::UnexpectedSelector { ref selector } if selector == "ui"),
        "{err}"
    );
    let text = err.to_string();
    assert!(text.contains("build accepts at most one selector"), "{text}");
    assert!(!text.contains("build-bundle"), "{text}");
}

#[test]
fn parses_selector_release_and_clean() {
    let options =
        BuildBundleOptions::parse(vec!["full".to_string(), "--release".to_string(), "--clean".to_string()]).unwrap();

    assert!(options.clean);
    assert!(options.release);
    assert_eq!(options.selector, "full");
    assert_eq!(options.target_platform, None);
    assert!(!options.help);
}

#[test]
fn accepts_just_option_separator() {
    let options = BuildBundleOptions::parse(vec!["ui".to_string(), "--".to_string(), "--release".to_string()]).unwrap();

    assert_eq!(options.selector, "ui");
    assert!(options.release);
}

#[test]
fn help_is_a_build_selector_not_a_positional_help_alias() {
    let options = BuildBundleOptions::parse(vec!["help".to_string()]).unwrap();

    assert_eq!(options.selector, "help");
    assert!(!options.help);
}

#[test]
fn parses_target_platform() {
    let options = BuildBundleOptions::parse(vec!["ui".to_string(), "--target-platform=steamos".to_string()]).unwrap();

    assert_eq!(options.target_platform, Some(TargetPlatform::SteamOS));
}

#[test]
fn defaults_to_staging_without_packaging() {
    let options = BuildBundleOptions::parse(vec!["full".to_string()]).unwrap();

    assert!(!options.package);
    assert_eq!(options.signing_identity, None);
    assert_eq!(options.notarize_profile, None);
}

#[test]
fn parses_packaging_flags() {
    let options = BuildBundleOptions::parse(vec![
        "full".to_string(),
        "--package".to_string(),
        "--signing-identity".to_string(),
        "Developer ID Application: Acacia".to_string(),
        "--notarize-profile=acacia-notary".to_string(),
    ])
    .unwrap();

    assert!(options.package);
    assert!(options.release);
    assert_eq!(
        options.signing_identity.as_deref(),
        Some("Developer ID Application: Acacia")
    );
    assert_eq!(options.notarize_profile.as_deref(), Some("acacia-notary"));
}

#[test]
fn rejects_lone_hyphen_as_an_option() {
    let err = BuildBundleOptions::parse(vec!["-".to_string()]).unwrap_err();
    assert!(
        matches!(
            err,
            BundleError::ParseOptions(acacia_dev_support::ParseArgsError::UnexpectedDash { ref command })
                if command == "bundle build"
        ),
        "{err}"
    );
    let text = err.to_string();
    assert!(!text.contains("Usage:"), "{text}");
}

#[test]
fn rejects_unknown_target_platform() {
    let err = BuildBundleOptions::parse(vec!["--target-platform".to_string(), "arch".to_string()]).unwrap_err();
    assert!(
        matches!(
            err,
            BundleError::ParseOptions(acacia_dev_support::ParseArgsError::Clap { ref command, ref source })
                if command == "bundle build" && source.kind() == clap::error::ErrorKind::ValueValidation
        ),
        "{err}"
    );
    let text = err.to_string();
    assert!(text.contains("unknown target platform"), "{text}");
}
