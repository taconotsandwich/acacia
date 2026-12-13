use super::BuildFeaturesSection;

#[test]
fn default_switches_select_runtime_features() {
    assert_eq!(
        BuildFeaturesSection::default().runtime_cargo_features(),
        [
            "platform-accessibility",
            "linux-x11",
            "linux-wayland",
            "linux-decorations",
            "async-loading",
            "submit-validation",
            "runtime-codecs",
            "parallel",
            "input-maps",
            "lockfree-handles",
            "concurrent-registry",
            "audio-vorbis",
            "audio-wav",
            "audio-flac",
            "audio-mp3",
            "audio-opus",
            "audio-qoa",
            "audio-convolution",
            "audio-analysis",
        ]
    );
}

#[test]
fn runtime_capabilities_can_be_disabled_independently() {
    for (setting, feature) in [
        ("platform_accessibility", "platform-accessibility"),
        ("async_loading", "async-loading"),
        ("submit_validation", "submit-validation"),
        ("runtime_codecs", "runtime-codecs"),
        ("parallel", "parallel"),
        ("input_maps", "input-maps"),
        ("lockfree_handles", "lockfree-handles"),
        ("concurrent_assets", "concurrent-registry"),
        ("audio_vorbis", "audio-vorbis"),
        ("audio_wav", "audio-wav"),
        ("audio_flac", "audio-flac"),
        ("audio_mp3", "audio-mp3"),
        ("audio_opus", "audio-opus"),
        ("audio_qoa", "audio-qoa"),
        ("audio_convolution", "audio-convolution"),
        ("audio_analysis", "audio-analysis"),
    ] {
        let settings = super::parse_features(&format!("{setting} = false")).unwrap();
        let mut expected = BuildFeaturesSection::default().runtime_cargo_features();
        expected.retain(|name| *name != feature);
        assert_eq!(settings.runtime_cargo_features(), expected, "{setting}");
    }
}

#[test]
fn linux_window_features_follow_the_switches_and_decorations_require_wayland() {
    for (x11, wayland, decorations) in [(true, false, true), (false, true, false), (true, true, true)] {
        let features = BuildFeaturesSection {
            linux_x11: x11,
            linux_wayland: wayland,
            linux_decorations: decorations,
            ..Default::default()
        }
        .runtime_cargo_features();
        assert_eq!(features.contains(&"linux-x11"), x11);
        assert_eq!(features.contains(&"linux-wayland"), wayland);
        assert_eq!(features.contains(&"linux-decorations"), wayland && decorations);
    }
}

#[test]
fn hardware_audio_backends_hrtf_and_parallel_3d_physics_are_opt_in() {
    for (setting, feature) in [
        ("audio_asio", "audio-asio"),
        ("audio_jack", "audio-jack"),
        ("audio_pipewire", "audio-pipewire"),
        ("audio_pulseaudio", "audio-pulseaudio"),
        ("audio_hrtf", "audio-hrtf"),
        ("physics3d_parallel", "physics3d-parallel"),
    ] {
        let defaults = BuildFeaturesSection::default().runtime_cargo_features();
        assert!(!defaults.contains(&feature));
        let enabled = super::parse_features(&format!("{setting} = true")).unwrap();
        let mut expected = defaults;
        expected.push(feature);
        assert_eq!(enabled.runtime_cargo_features(), expected, "{setting}");
    }
}
