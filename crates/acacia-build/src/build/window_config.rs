use acacia_project::manifest::BuildFeaturesSection;

use crate::platform::TargetPlatform;

use super::BuildError;

pub(super) fn validate_window_build_config(
    target: TargetPlatform,
    windowed: bool,
    features: &BuildFeaturesSection,
) -> Result<(), BuildError> {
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
