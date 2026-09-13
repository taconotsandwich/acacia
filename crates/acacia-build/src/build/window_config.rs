use acacia_project::manifest::BuildFeaturesSection;

use crate::platform::TargetPlatform;

use super::CliError;

pub(super) fn window_cargo_features(features: &BuildFeaturesSection) -> Vec<String> {
    [
        (features.platform_accessibility, "platform-accessibility"),
        (features.linux_x11, "linux-x11"),
        (features.linux_wayland, "linux-wayland"),
        (
            features.linux_wayland && features.linux_decorations,
            "linux-decorations",
        ),
    ]
    .into_iter()
    .filter(|(enabled, _)| *enabled)
    .map(|(_, name)| name.to_string())
    .collect()
}

pub(super) fn validate_window_build_config(
    target: TargetPlatform,
    windowed: bool,
    features: &BuildFeaturesSection,
) -> Result<(), CliError> {
    let linux = matches!(
        target,
        TargetPlatform::Linux
            | TargetPlatform::SteamOS
            | TargetPlatform::Fedora
            | TargetPlatform::Ubuntu
    );
    if linux && windowed && !features.linux_x11 && !features.linux_wayland {
        return Err(CliError::Other(
            "Linux window builds require build.features.linux_x11 or build.features.linux_wayland"
                .to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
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
                let cargo = build_features_cargo_features(&features, profile);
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
}
