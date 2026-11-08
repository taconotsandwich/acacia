use super::*;

/// Resolves options that set no spatializer name, so nothing is read through
/// a pointer.
fn resolve(options: &FfiAudioPlayOptions) -> Result<PlayOptions, crate::AudioError> {
    assert_eq!(options.flags & PLAY_OPT_SPATIALIZER, 0);
    // SAFETY: the spatializer flag is clear, so `spatializer_name` is never
    // read.
    unsafe { resolve_play_options(Some(options), None, false) }
}

#[test]
fn authored_fade_shape_crosses_play_options_and_invalid_values_fail() {
    let mut options = FfiAudioPlayOptions {
        flags: PLAY_OPT_FADE_IN,
        fade_in_shape: 3,
        fade_in_seconds: 0.25,
        ..Default::default()
    };
    assert_eq!(resolve(&options).unwrap().fade_in, Fade::s_curve(0.25));
    options.fade_in_shape = 255;
    assert!(resolve(&options).is_err());
    options.fade_in_shape = 0;
    options.fade_in_seconds = f32::NAN;
    assert!(resolve(&options).is_err());
}
