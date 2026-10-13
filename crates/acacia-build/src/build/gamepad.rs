use acacia_project::manifest::BuildFeaturesSection;

use crate::platform::{BuildProfile, TargetPlatform};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GamepadBackend {
    Disabled,
    Unsupported,
    Gilrs,
}

pub(super) fn select(
    features: &BuildFeaturesSection,
    profile: BuildProfile,
    target: TargetPlatform,
) -> GamepadBackend {
    if profile == BuildProfile::Release && !features.gamepad {
        return GamepadBackend::Disabled;
    }
    match target {
        TargetPlatform::Windows
        | TargetPlatform::Linux
        | TargetPlatform::SteamOS
        | TargetPlatform::Fedora
        | TargetPlatform::Ubuntu
        | TargetPlatform::MacOS
        | TargetPlatform::Web => GamepadBackend::Gilrs,
        TargetPlatform::Ios
        | TargetPlatform::IosSimulator
        | TargetPlatform::Android
        | TargetPlatform::Bare => GamepadBackend::Unsupported,
    }
}

pub(super) fn report(
    features: &BuildFeaturesSection,
    profile: BuildProfile,
    target: TargetPlatform,
) {
    match select(features, profile, target) {
        GamepadBackend::Disabled => eprintln!("  gamepad: disabled by build configuration"),
        GamepadBackend::Unsupported => eprintln!(
            "  gamepad: no supported backend for {}; not included",
            target.package_token()
        ),
        GamepadBackend::Gilrs => eprintln!("  gamepad: gilrs"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::runtime::build_features_cargo_features;

    #[test]
    fn unsupported_targets_never_select_the_gamepad_backend_in_either_profile() {
        for target in [
            TargetPlatform::Ios,
            TargetPlatform::IosSimulator,
            TargetPlatform::Android,
            TargetPlatform::Bare,
        ] {
            for profile in [BuildProfile::Dev, BuildProfile::Release] {
                for gamepad in [false, true] {
                    let features = BuildFeaturesSection {
                        gamepad,
                        ..Default::default()
                    };
                    let expected = if profile == BuildProfile::Release && !gamepad {
                        GamepadBackend::Disabled
                    } else {
                        GamepadBackend::Unsupported
                    };
                    assert_eq!(select(&features, profile, target), expected);
                    assert!(!build_features_cargo_features(&features, profile, target)
                        .iter()
                        .any(|feature| feature == "gamepad"));
                }
            }
        }
    }

    #[test]
    fn supported_targets_preserve_gamepad_profile_and_knob_selection() {
        for target in [
            TargetPlatform::Windows,
            TargetPlatform::Linux,
            TargetPlatform::SteamOS,
            TargetPlatform::Fedora,
            TargetPlatform::Ubuntu,
            TargetPlatform::MacOS,
            TargetPlatform::Web,
        ] {
            for profile in [BuildProfile::Dev, BuildProfile::Release] {
                for gamepad in [false, true] {
                    let features = BuildFeaturesSection {
                        gamepad,
                        ..Default::default()
                    };
                    let enabled = profile == BuildProfile::Dev || gamepad;
                    assert_eq!(
                        select(&features, profile, target) == GamepadBackend::Gilrs,
                        enabled
                    );
                    assert_eq!(
                        build_features_cargo_features(&features, profile, target)
                            .iter()
                            .any(|feature| feature == "gamepad"),
                        enabled
                    );
                }
            }
        }
    }
}
