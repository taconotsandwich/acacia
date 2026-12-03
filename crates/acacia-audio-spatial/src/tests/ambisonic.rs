use super::*;

#[test]
fn validate_normalizes_the_rotation_and_keeps_format_and_space() {
    let options = AmbisonicOptions {
        format: AmbisonicFormat::Fuma,
        rotation: Quat::from_xyzw(0.0, 0.0, 0.0, 2.0),
        space: AmbisonicSpace::Listener,
    };
    assert_eq!(
        options.validate().unwrap(),
        AmbisonicOptions {
            format: AmbisonicFormat::Fuma,
            rotation: Quat::IDENTITY,
            space: AmbisonicSpace::Listener,
        }
    );

    let turned = Quat::from_rotation_y(0.5);
    let validated = AmbisonicOptions {
        rotation: turned * 3.0,
        ..options
    }
    .validate()
    .unwrap();
    assert!(validated.rotation.abs_diff_eq(turned, 1e-6), "{:?}", validated.rotation);

    for rotation in [
        Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
        Quat::from_xyzw(f32::NAN, 0.0, 0.0, 1.0),
    ] {
        assert!(AmbisonicOptions { rotation, ..options }.validate().is_err());
    }
}
