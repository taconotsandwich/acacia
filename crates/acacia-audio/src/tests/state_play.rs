use super::*;

#[test]
fn fade_factories_keep_the_requested_shape() {
    assert_eq!(Fade::ease_in(0.5).shape, crate::FadeShape::EaseIn);
    assert_eq!(Fade::ease_out(0.5).shape, crate::FadeShape::EaseOut);
    assert_eq!(Fade::s_curve(0.5).shape, crate::FadeShape::SCurve);
}

#[test]
fn play_rejects_nine_channel_clips_before_enqueueing() {
    let config = crate::AudioConfig::default();
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let mut state = AudioState::new(sender, &config);
    let clip = AudioClip::buffered(vec![0.0; 9].into(), 48_000, 9, 1, 0.0);

    let error = state.play(&clip, &PlayOptions::default()).unwrap_err();

    assert!(matches!(
        error,
        AudioError::TooManyChannels {
            channels: 9,
            max_channels: 8
        }
    ));
    assert!(receiver.is_empty());
    assert_eq!(state.diagnostics().voices_rejected, 1);
}

#[test]
fn play_rejects_five_times_source_rate_before_enqueueing() {
    let config = crate::AudioConfig::default();
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let mut state = AudioState::new(sender, &config);
    let clip = AudioClip::buffered(vec![0.0].into(), 240_000, 1, 1, 0.0);

    let error = state.play(&clip, &PlayOptions::default()).unwrap_err();

    assert!(matches!(
        error,
        AudioError::SampleRateRatioExceeded {
            ratio,
            max_ratio: 4.0
        } if ratio == 5.0
    ));
    assert!(receiver.is_empty());
    assert_eq!(state.diagnostics().voices_rejected, 1);
}
