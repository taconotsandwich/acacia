use super::*;
use acacia_build::EnvOverrides;

fn overrides(identity: &str, profile: &str) -> EnvOverrides {
    EnvOverrides {
        codesign_identity: Some(identity.to_owned()),
        notarize_profile: Some(profile.to_owned()),
    }
}

fn options(args: &[&str]) -> BuildBundleOptions {
    BuildBundleOptions::parse(args.iter().map(|arg| (*arg).to_owned()).collect()).unwrap()
}

#[test]
fn package_flags_beat_the_injected_identity_and_profile() {
    let options = options(&[
        "--package",
        "--signing-identity=flag-identity",
        "--notarize-profile=flag-profile",
    ]);
    let overrides = overrides("env-identity", "env-profile");
    let resolved = validate_packaging_options(&options, HostPlatform::MacOs, true, &overrides)
        .unwrap()
        .unwrap();
    assert_eq!(resolved.signing_identity, "flag-identity");
    assert_eq!(resolved.notarize_profile, Some("flag-profile"));
}

#[test]
fn package_environment_supplies_each_missing_flag() {
    let overrides = overrides("env-identity", "env-profile");
    for (args, identity, profile) in [
        (vec!["--package"], "env-identity", "env-profile"),
        (
            vec!["--package", "--signing-identity=flag-identity"],
            "flag-identity",
            "env-profile",
        ),
        (
            vec!["--package", "--notarize-profile=flag-profile"],
            "env-identity",
            "flag-profile",
        ),
    ] {
        let options = options(&args);
        let resolved = validate_packaging_options(&options, HostPlatform::MacOs, true, &overrides)
            .unwrap()
            .unwrap();
        assert_eq!(resolved.signing_identity, identity);
        assert_eq!(resolved.notarize_profile, Some(profile));
    }
}

#[test]
fn blank_signing_environment_counts_as_unset() {
    let options = options(&["--package"]);
    let overrides = overrides(" \t", "\n ");
    let resolved = validate_packaging_options(&options, HostPlatform::MacOs, true, &overrides)
        .unwrap()
        .unwrap();
    assert_eq!(resolved.signing_identity, "-");
    assert_eq!(resolved.notarize_profile, None);
}

#[test]
fn signing_environment_is_ignored_off_macos_and_without_packaging() {
    let overrides = overrides("-", "env-profile");
    for (args, platform, headed) in [
        (vec![], HostPlatform::MacOs, true),
        (vec![], HostPlatform::MacOs, false),
        (vec![], HostPlatform::Linux, true),
        (vec!["--package"], HostPlatform::Linux, true),
        (vec!["--package"], HostPlatform::Linux, false),
    ] {
        let options = options(&args);
        assert!(
            validate_packaging_options(&options, platform, headed, &overrides)
                .unwrap()
                .is_none()
        );
    }
}

#[test]
fn environment_profile_requires_a_non_ad_hoc_identity() {
    for args in [vec!["--package"], vec!["--package", "--signing-identity=-"]] {
        let options = options(&args);
        for identity in ["-", "", " \t"] {
            let overrides = overrides(identity, "env-profile");
            assert_eq!(
                validate_packaging_options(&options, HostPlatform::MacOs, true, &overrides)
                    .unwrap_err()
                    .to_string(),
                "--notarize-profile requires a non-ad-hoc --signing-identity"
            );
        }
    }
    let options = options(&["--package", "--signing-identity=-"]);
    assert!(
        validate_packaging_options(
            &options,
            HostPlatform::MacOs,
            true,
            &overrides("env-identity", "env-profile"),
        )
        .is_err()
    );
}

#[test]
fn install_identity_prefers_the_flag_then_the_environment() {
    for (flag, environment, expected) in [
        (Some("flag-identity"), "env-identity", "flag-identity"),
        (Some("-"), "env-identity", "-"),
        (Some("-"), "", "-"),
        (None, "env-identity", "env-identity"),
    ] {
        let overrides = overrides(environment, "ignored-profile");
        let (resolved, warning) = MacosPackageOptions::for_install(flag, &overrides);
        assert_eq!(resolved.signing_identity, expected);
        assert_eq!(resolved.notarize_profile, None, "install never notarizes");
        assert_eq!(warning, None, "a chosen identity, ad hoc included, needs no warning");
    }
}

#[test]
fn install_without_an_identity_signs_ad_hoc_with_a_warning() {
    for environment in [None, Some(""), Some(" \t")] {
        let overrides = EnvOverrides {
            codesign_identity: environment.map(str::to_owned),
            notarize_profile: None,
        };
        let (resolved, warning) = MacosPackageOptions::for_install(None, &overrides);
        assert_eq!(resolved.signing_identity, "-");
        let warning = warning.unwrap();
        assert!(warning.contains(EnvOverrides::CODESIGN_IDENTITY), "{warning}");
        assert!(warning.contains("--signing-identity -"), "{warning}");
    }
}
