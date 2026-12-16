use super::*;

fn continuous(flags: AudioEventParameterFlags) -> AudioEventParameterInfo {
    AudioEventParameterInfo {
        name: "Speed".into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 2.0,
            default: 0.5,
        },
        flags,
    }
}

#[test]
fn a_velocity_parameter_glides_toward_its_target_at_its_velocity() {
    let definition = continuous(AudioEventParameterFlags::VELOCITY);
    let mut value = ParameterValue::new(&definition);
    assert_eq!((value.value, value.target), (0.5, 0.5));
    value.set(&definition, 1.5).unwrap();
    assert_eq!((value.value, value.target), (0.5, 1.5));
    value.advance(0.25);
    assert_eq!(value.value, 0.75);
    value.advance(0.5);
    assert_eq!(value.value, 1.25);
    value.advance(1.0);
    assert_eq!(value.value, 1.5, "it stops at the target");

    value.set(&definition, 0.0).unwrap();
    value.advance(0.5);
    assert_eq!(value.value, 1.0, "it glides down too");
    value.advance(-1.0);
    assert_eq!(value.value, 1.0, "time never runs backward");
}

#[test]
fn a_plain_parameter_jumps_to_its_clamped_target() {
    let definition = continuous(AudioEventParameterFlags::empty());
    let mut value = ParameterValue::new(&definition);
    value.set(&definition, 3.0).unwrap();
    assert_eq!((value.value, value.target), (2.0, 2.0));
    assert!(value.set(&definition, f32::NAN).is_err());
    assert!(
        value
            .set(&continuous(AudioEventParameterFlags::READ_ONLY), 1.0)
            .is_err()
    );
}
