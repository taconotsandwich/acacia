use super::*;
use acacia_core::engine::ToGlam;
use acacia_core::{Quaternion, Vector3};

#[test]
fn normalized_options_keep_format_and_space() {
    let options = AudioAmbisonicOptions {
        format: AudioAmbisonicFormat::Fuma,
        rotation: Quaternion::new(0.0, 0.0, 0.0, 2.0),
        space: AudioAmbisonicSpace::Listener,
    };
    assert_eq!(
        crate::engine::normalized_ambisonic_options(options).unwrap(),
        AudioAmbisonicOptions {
            format: AudioAmbisonicFormat::Fuma,
            rotation: Quaternion::IDENTITY,
            space: AudioAmbisonicSpace::Listener,
        }
    );

    let turned = Quaternion::create_from_axis_angle(Vector3::UNIT_Y, 0.5);
    let validated = crate::engine::normalized_ambisonic_options(AudioAmbisonicOptions {
        rotation: turned * 3.0,
        ..options
    })
    .unwrap();
    assert!(
        validated.rotation.to_glam().abs_diff_eq(turned.to_glam(), 1e-6),
        "{:?}",
        validated.rotation
    );

    for rotation in [
        Quaternion::new(0.0, 0.0, 0.0, 0.0),
        Quaternion::new(f32::NAN, 0.0, 0.0, 1.0),
    ] {
        assert!(crate::engine::normalized_ambisonic_options(AudioAmbisonicOptions { rotation, ..options }).is_err());
    }
}
