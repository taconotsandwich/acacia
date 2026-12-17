use super::*;

#[test]
fn invalid_clock_override_preserves_the_previous_valid_configuration() {
    let mut backend = RuntimePlayBackend::new(&[]);
    let valid = ControlledClock {
        frame_delta: 0.01,
        fixed_delta: None,
    };
    backend.set_controlled_clock(valid).unwrap();
    for value in [0.0, -0.01, f32::NAN, f32::INFINITY, 0.2] {
        for clock in [
            ControlledClock {
                frame_delta: value,
                fixed_delta: None,
            },
            ControlledClock {
                frame_delta: 0.01,
                fixed_delta: Some(value),
            },
        ] {
            assert!(backend.set_controlled_clock(clock).is_err());
            assert_eq!(backend.controlled_clock(), Some(valid));
        }
    }
}
