use super::*;
use crate::{build::runtime::build_features_cargo_features, platform::BuildProfile};

#[test]
fn linux_window_builds_require_a_window_backend() {
    let features = BuildFeaturesSection {
        linux_x11: false,
        linux_wayland: false,
        ..Default::default()
    };
    for target in [
        TargetPlatform::Linux,
        TargetPlatform::SteamOS,
        TargetPlatform::Fedora,
        TargetPlatform::Ubuntu,
    ] {
        assert!(validate_window_build_config(target, true, &features).is_err());
        assert!(validate_window_build_config(target, false, &features).is_ok());
    }
    assert!(validate_window_build_config(TargetPlatform::MacOS, true, &features).is_ok());
}

#[test]
fn linux_backends_and_decorations_follow_the_project_in_every_profile() {
    for profile in [BuildProfile::Dev, BuildProfile::Release] {
        for (x11, wayland, decorations) in [
            (true, false, true),
            (false, true, false),
            (true, true, true),
        ] {
            let features = BuildFeaturesSection {
                linux_x11: x11,
                linux_wayland: wayland,
                linux_decorations: decorations,
                ..Default::default()
            };
            validate_window_build_config(TargetPlatform::Linux, true, &features).unwrap();
            let cargo = build_features_cargo_features(&features, profile, TargetPlatform::MacOS);
            for (name, enabled) in [
                ("linux-x11", x11),
                ("linux-wayland", wayland),
                ("linux-decorations", wayland && decorations),
            ] {
                assert_eq!(cargo.iter().any(|feature| feature == name), enabled);
            }
        }
    }
}
