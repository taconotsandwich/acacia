use super::*;
use gilrs::ff::{BaseEffectType, Ticks};

#[test]
fn rumble_request_builds_a_two_motor_effect_for_the_pad() {
    let mut pads = super::super::Pads::<u32>::new();
    for pad in [1, 2] {
        pads.connect(
            pad,
            "Test pad".to_string(),
            crate::types::GamepadModel::Generic,
        );
    }
    let device = pads.devices[1].id;
    let request = rumble_request(&pads, device, 0.25, 0.75, 0.25)
        .expect("rumble builds an effect for the pad");
    assert_eq!(request.pad, 2);
    assert_eq!(
        request.motors[0].kind,
        BaseEffectType::Strong { magnitude: 16_383 }
    );
    assert_eq!(
        request.motors[1].kind,
        BaseEffectType::Weak { magnitude: 49_151 }
    );
    for motor in request.motors {
        assert_eq!(motor.scheduling.play_for, Ticks::from_ms(250));
        assert_eq!(motor.scheduling.after, Ticks::default());
        assert_eq!(motor.scheduling.with_delay, Ticks::default());
    }
    assert_eq!(request.repeat, Repeat::For(Ticks::from_ms(250)));
    assert!(rumble_request(&pads, device, 1.0, 1.0, 0.0).is_none());
    assert!(rumble_request(&pads, device, 0.0, 0.0, 1.0).is_none());
    assert!(rumble_request(&pads, device, f32::NAN, 0.5, 1.0).is_none());
    assert!(rumble_request(&pads, device, 0.5, 0.5, f32::INFINITY).is_none());
    assert!(rumble_request(&pads, crate::DeviceId(u32::MAX), 1.0, 1.0, 1.0).is_none());
    let request = rumble_request(&pads, device, -1.0, 2.0, 0.001).unwrap();
    assert_eq!(
        request.motors[0].kind,
        BaseEffectType::Strong { magnitude: 0 }
    );
    assert_eq!(
        request.motors[1].kind,
        BaseEffectType::Weak {
            magnitude: u16::MAX
        }
    );
    pads.disconnect(2);
    assert!(rumble_request(&pads, device, 1.0, 1.0, 1.0).is_none());
}
