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
#[path = "../tests/build/window_config/mod.rs"]
mod tests;
