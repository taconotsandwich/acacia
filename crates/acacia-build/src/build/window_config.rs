use acacia_project::manifest::BuildFeaturesSection;

use crate::platform::TargetPlatform;

use super::CliError;

pub(super) fn validate_window_build_config(
    target: TargetPlatform,
    windowed: bool,
    features: &BuildFeaturesSection,
) -> Result<(), CliError> {
    let linux = matches!(
        target,
        TargetPlatform::Linux | TargetPlatform::SteamOS | TargetPlatform::Fedora | TargetPlatform::Ubuntu
    );
    if linux && windowed && !features.linux_x11 && !features.linux_wayland {
        return Err(crate::error::HostBuildError::LinuxWindowBackendRequired.into());
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/build/window_config/mod.rs"]
mod tests;
