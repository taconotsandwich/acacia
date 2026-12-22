use super::*;

#[test]
fn a_fade_needs_finite_nonnegative_seconds() {
    for seconds in [0.0, 0.25, 30.0] {
        assert!(AudioFade::linear(seconds).validate().is_ok(), "{seconds}");
    }
    for seconds in [-0.001, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(
            matches!(
                AudioFade::s_curve(seconds).validate(),
                Err(acacia_audio_core::AudioError::InvalidParameter { name: "seconds", .. })
            ),
            "{seconds}"
        );
    }
}
