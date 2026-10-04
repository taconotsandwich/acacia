use super::*;

#[test]
fn audio_backends_are_opt_in_and_survive_runtime_feature_forwarding() {
    use crate::build::runtime::{build_features_cargo_features, runtime_cargo_feature_arg};
    use crate::platform::BuildProfile;
    use acacia_project::manifest::BuildFeaturesSection;
    for (name, enabled, targets) in [
        (
            "audio-asio",
            BuildFeaturesSection {
                audio_asio: true,
                ..Default::default()
            },
            &[TargetPlatform::Windows][..],
        ),
        (
            "audio-jack",
            BuildFeaturesSection {
                audio_jack: true,
                ..Default::default()
            },
            &[
                TargetPlatform::Linux,
                TargetPlatform::SteamOS,
                TargetPlatform::Fedora,
                TargetPlatform::Ubuntu,
                TargetPlatform::MacOS,
                TargetPlatform::Windows,
            ][..],
        ),
        (
            "audio-pipewire",
            BuildFeaturesSection {
                audio_pipewire: true,
                ..Default::default()
            },
            &[
                TargetPlatform::Linux,
                TargetPlatform::SteamOS,
                TargetPlatform::Fedora,
                TargetPlatform::Ubuntu,
            ][..],
        ),
        (
            "audio-pulseaudio",
            BuildFeaturesSection {
                audio_pulseaudio: true,
                ..Default::default()
            },
            &[
                TargetPlatform::Linux,
                TargetPlatform::SteamOS,
                TargetPlatform::Fedora,
                TargetPlatform::Ubuntu,
            ][..],
        ),
    ] {
        for profile in [BuildProfile::Dev, BuildProfile::Release] {
            for target in targets {
                let default = build_features_cargo_features(
                    &BuildFeaturesSection::default(),
                    profile,
                    *target,
                );
                assert!(!default.iter().any(|feature| feature == name));
                let features = build_features_cargo_features(&enabled, profile, *target);
                assert!(features.iter().any(|feature| feature == name));
                let forwarded = runtime_cargo_feature_arg(*target, &features)
                    .unwrap()
                    .unwrap();
                assert!(forwarded.split(',').any(|feature| feature == name));
            }
        }
    }
}
