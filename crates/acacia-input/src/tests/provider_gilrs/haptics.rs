use super::super::tests::MotorCall::{Create, Play, Stop};
use super::super::tests::{OutputCall, RecordingMotors, RecordingOutputs, take};
use super::*;
use crate::types::GamepadModel;

fn two_pads() -> (super::super::Pads<u32>, InputDeviceId) {
    let mut pads = super::super::Pads::<u32>::new();
    for pad in [1, 2] {
        pads.connect(pad, "Test pad".to_string(), GamepadModel::Generic, None);
    }
    let device = pads.devices[1].id;
    (pads, device)
}

#[test]
fn rumble_request_names_the_pad_its_motor_magnitudes_and_its_length() {
    let (mut pads, device) = two_pads();
    let request = rumble_request(&pads, device, 0.25, 0.75, 0.25).expect("rumble has a request for the pad");
    assert_eq!(request.pad, 2);
    assert_eq!(request.magnitudes, [16_383, 49_151]);
    assert_eq!(request.play_for, Ticks::from_ms(250));
    assert!(rumble_request(&pads, device, 1.0, 1.0, 0.0).is_none());
    assert!(rumble_request(&pads, device, 0.0, 0.0, 1.0).is_none());
    assert!(rumble_request(&pads, device, f32::NAN, 0.5, 1.0).is_none());
    assert!(rumble_request(&pads, device, 0.5, f32::NAN, 1.0).is_none());
    assert!(rumble_request(&pads, device, 0.5, 0.5, f32::INFINITY).is_none());
    assert!(rumble_request(&pads, device, 0.5, 0.5, -1.0).is_none());
    assert!(rumble_request(&pads, InputDeviceId(u32::MAX), 1.0, 1.0, 1.0).is_none());
    let request = rumble_request(&pads, device, -1.0, 2.0, 0.001).unwrap();
    assert_eq!(request.magnitudes, [0, u16::MAX]);
    let request = rumble_request(&pads, device, 1.0, 0.0, 0.0004).unwrap();
    assert_eq!(
        request.play_for,
        Ticks::from_ms(1),
        "a length under a millisecond still plays"
    );
    pads.disconnect(2);
    assert!(rumble_request(&pads, device, 1.0, 1.0, 1.0).is_none());
}

#[test]
fn a_later_rumble_retunes_the_effects_a_pad_plays_and_never_stops_them_first() {
    let (pads, device) = two_pads();
    let mut motors = RecordingMotors::default();
    let calls = motors.calls.clone();
    let mut haptics = PadHaptics::<u32>::new(None);

    haptics.set_motors(&mut motors, &pads, device, (0.25, 0.75), 0.25);
    assert_eq!(
        take(&calls),
        [
            Create(2, Motor::Strong, 0),
            Create(2, Motor::Weak, 1),
            Play(0, 16_383, Ticks::from_ms(250)),
            Play(1, 49_151, Ticks::from_ms(250)),
        ]
    );
    haptics.set_motors(&mut motors, &pads, device, (1.0, 0.0), 1.0);
    assert_eq!(
        take(&calls),
        [
            Play(0, u16::MAX, Ticks::from_ms(1000)),
            Play(1, 0, Ticks::from_ms(1000))
        ]
    );
    haptics.set_motors(&mut motors, &pads, device, (0.0, 0.0), 1.0);
    assert_eq!(take(&calls), [Stop(0), Stop(1)]);
    haptics.set_motors(&mut motors, &pads, device, (0.5, 0.5), 0.5);
    assert_eq!(
        take(&calls),
        [
            Play(0, 32_767, Ticks::from_ms(500)),
            Play(1, 32_767, Ticks::from_ms(500))
        ]
    );

    let other = pads.devices[0].id;
    haptics.set_motors(&mut motors, &pads, other, (1.0, 1.0), 0.5);
    assert_eq!(
        take(&calls),
        [
            Create(1, Motor::Strong, 2),
            Create(1, Motor::Weak, 3),
            Play(2, u16::MAX, Ticks::from_ms(500)),
            Play(3, u16::MAX, Ticks::from_ms(500)),
        ]
    );
    haptics.set_motors(&mut motors, &pads, InputDeviceId(u32::MAX), (1.0, 1.0), 1.0);
    assert!(
        take(&calls).is_empty(),
        "a device that is no pad of the provider moves nothing"
    );
}

#[test]
fn a_pad_without_force_feedback_keeps_no_effects() {
    let (pads, device) = two_pads();
    let mut motors = RecordingMotors::default();
    motors.still.push(2);
    let calls = motors.calls.clone();
    let mut haptics = PadHaptics::<u32>::new(None);

    haptics.set_motors(&mut motors, &pads, device, (1.0, 1.0), 1.0);
    haptics.stop(&mut motors, device);
    assert!(take(&calls).is_empty());
    assert!(haptics.effects.is_empty());

    motors.still.clear();
    haptics.set_motors(&mut motors, &pads, device, (1.0, 1.0), 1.0);
    assert_eq!(take(&calls).len(), 4, "the pad is asked again at its next rumble");
}

#[test]
fn stopping_a_pad_stops_its_motors_and_its_trigger_effects() {
    let (pads, device) = two_pads();
    let mut motors = RecordingMotors::default();
    let calls = motors.calls.clone();
    let outputs = RecordingOutputs {
        calls: Default::default(),
        has_outputs: true,
    };
    let output_calls = outputs.calls.clone();
    let mut haptics = PadHaptics::<u32>::new(Some(Box::new(outputs)));

    haptics.set_motors(&mut motors, &pads, device, (1.0, 1.0), 1.0);
    take(&calls);
    haptics.stop(&mut motors, device);
    assert_eq!(take(&calls), [Stop(0), Stop(1)]);
    assert_eq!(take(&output_calls), [OutputCall::Stop(device)]);

    haptics.set_motors(&mut motors, &pads, device, (0.0, 0.0), 1.0);
    assert_eq!(take(&calls), [Stop(0), Stop(1)]);
    assert!(
        take(&output_calls).is_empty(),
        "a rumble that asks for no motion leaves the trigger effects as they are"
    );
}

#[test]
fn a_pad_that_goes_loses_its_effects_and_the_outputs_hear_of_every_pad() {
    let mut pads = super::super::Pads::<u32>::new();
    let mut motors = RecordingMotors::default();
    let calls = motors.calls.clone();
    let outputs = RecordingOutputs {
        calls: Default::default(),
        has_outputs: true,
    };
    let output_calls = outputs.calls.clone();
    let mut haptics = PadHaptics::<u32>::new(Some(Box::new(outputs)));

    pads.connect(
        1,
        "DualSense".to_string(),
        GamepadModel::PlayStation,
        Some((0x054C, 0x0CE6)),
    );
    pads.connect(2, "Pad".to_string(), GamepadModel::Generic, None);
    let [first, second] = [0, 1].map(|index| pads.devices[index].id);
    haptics.sync(&mut motors, &mut pads);
    assert_eq!(
        take(&output_calls),
        [OutputCall::Connect(first, 0x054C, 0x0CE6)],
        "a pad that reports no ids is no pad the outputs can find"
    );
    assert!(pads.changes.is_empty());

    for device in [first, second] {
        haptics.set_motors(&mut motors, &pads, device, (1.0, 1.0), 1.0);
    }
    take(&calls);
    haptics.sync(&mut motors, &mut pads);
    assert!(take(&calls).is_empty(), "pads that stay keep their effects");

    pads.disconnect(1);
    haptics.sync(&mut motors, &mut pads);
    assert_eq!(take(&calls), [Stop(0), Stop(1)]);
    assert_eq!(take(&output_calls), [OutputCall::Disconnect(first)]);
    assert_eq!(haptics.effects.keys().copied().collect::<Vec<_>>(), [second]);
}
