use super::*;

#[test]
fn normalized_options_keep_format_and_space() {
    let options = AudioAmbisonicOptions {
        format: AudioAmbisonicFormat::Fuma,
        rotation: Quat::from_xyzw(0.0, 0.0, 0.0, 2.0),
        space: AudioAmbisonicSpace::Listener,
    };
    assert_eq!(
        crate::engine::normalized_ambisonic_options(options).unwrap(),
        AudioAmbisonicOptions {
            format: AudioAmbisonicFormat::Fuma,
            rotation: Quat::IDENTITY,
            space: AudioAmbisonicSpace::Listener,
        }
    );

    let turned = Quat::from_rotation_y(0.5);
    let validated = crate::engine::normalized_ambisonic_options(AudioAmbisonicOptions {
        rotation: turned * 3.0,
        ..options
    })
    .unwrap();
    assert!(validated.rotation.abs_diff_eq(turned, 1e-6), "{:?}", validated.rotation);

    for rotation in [
        Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
        Quat::from_xyzw(f32::NAN, 0.0, 0.0, 1.0),
    ] {
        assert!(crate::engine::normalized_ambisonic_options(AudioAmbisonicOptions { rotation, ..options }).is_err());
    }
}
