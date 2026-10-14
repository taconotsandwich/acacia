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
#[path = "../tests/build/gamepad/mod.rs"]
mod tests;
