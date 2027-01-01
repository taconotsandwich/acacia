use super::*;

/// The defaults reproduce what the routing hardcoded before any of this
/// existed, so a surface nobody configures sounds exactly as it did.
#[test]
fn the_defaults_are_what_the_routing_used_to_hardcode() {
    let settings = VideoAudioSettings::default();

    assert_eq!(settings.volume(), 1.0);
    #[cfg(feature = "audio")]
    {
        assert_eq!(settings.bus(), acacia_audio::AudioBusId::MASTER);
        assert_eq!(settings.priority(), acacia_audio::AudioPriority::new(200));
    }
    assert!(!settings.muted());
    assert!(settings.enabled());
    assert_eq!(settings.mixer_volume(), Some(1.0));
}

/// Gain is refused rather than passed on when it is a value the mixer has no
/// reading of. One is not a ceiling: boosting a quiet clip is a real ask.
#[test]
fn a_volume_the_mixer_could_not_use_is_refused_but_a_loud_one_is_not() {
    let mut settings = VideoAudioSettings::default();

    settings.set_volume(-0.5);
    assert_eq!(settings.volume(), 0.0);

    settings.set_volume(f32::NAN);
    assert_eq!(settings.volume(), 0.0);

    settings.set_volume(f32::INFINITY);
    assert_eq!(settings.volume(), 0.0);

    settings.set_volume(4.0);
    assert_eq!(settings.volume(), 4.0, "one is the clip, not a ceiling");
}

/// The distinction the two flags exist for. Muting is a gain, so the voice
/// stays and the sample cursor the video clock follows keeps running;
/// disabling is an absence, so there is no voice at all.
#[test]
fn muting_asks_for_a_silent_voice_and_disabling_asks_for_none() {
    let mut settings = VideoAudioSettings::default();

    settings.set_muted(true);
    assert_eq!(settings.mixer_volume(), Some(0.0));

    settings.set_enabled(false);
    assert_eq!(settings.mixer_volume(), None);

    // Unmuting a disabled surface still has no voice to unmute, and the volume
    // it would have had is remembered for when one comes back.
    settings.set_muted(false);
    assert_eq!(settings.mixer_volume(), None);

    settings.set_enabled(true);
    assert_eq!(settings.mixer_volume(), Some(1.0));
}
