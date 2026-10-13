use super::*;

#[test]
fn authored_fade_shape_crosses_play_options_and_invalid_values_fail() {
    let mut options = FfiAudioPlayOptions {
        flags: PLAY_OPT_FADE_IN,
        fade_in_shape: 3,
        fade_in_seconds: 0.25,
        ..Default::default()
    };
    assert_eq!(
        unsafe { resolve_play_options(&options, None, false) }
            .unwrap()
            .fade_in,
        Fade::s_curve(0.25)
    );
    options.fade_in_shape = 255;
    assert!(unsafe { resolve_play_options(&options, None, false) }.is_err());
    options.fade_in_shape = 0;
    options.fade_in_seconds = f32::NAN;
    assert!(unsafe { resolve_play_options(&options, None, false) }.is_err());
}
