use super::*;
use crate::{build::runtime::build_features_cargo_features, platform::BuildProfile};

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
                let expected = if !gamepad {
                    GamepadBackend::Disabled
                } else {
                    GamepadBackend::Unsupported
                };
                assert_eq!(select(&features, target), expected);
                assert!(
                    !build_features_cargo_features(&features, profile, target)
                        .iter()
                        .any(|feature| feature == "gamepad")
                );
            }
        }
    }
}

#[test]
fn supported_targets_follow_the_gamepad_switch_in_either_profile() {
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
                let enabled = gamepad;
                assert_eq!(select(&features, target) == GamepadBackend::Gilrs, enabled);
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
