#[derive(Debug, PartialEq)]
enum UserRumbleCall {
    Start(InputDeviceId, f32, f32, f32),
    Stop(InputDeviceId),
    Triggers(InputDeviceId, f32, f32, f32),
    Effect(InputDeviceId, crate::GamepadTrigger, crate::InputTriggerEffect),
    LightBar(InputDeviceId, acacia_core::Color),
}

struct UserRumbleProvider {
    inner: MockProvider,
    calls: std::sync::Arc<std::sync::Mutex<Vec<UserRumbleCall>>>,
}

impl InputProvider for UserRumbleProvider {
    fn poll(&mut self, events: &mut Vec<RawInputEvent>, text: &mut Vec<crate::raw::TextInputEvent>, controls: &mut ControlPathInterner) {
        self.inner.poll(events, text, controls);
    }
    fn devices(&self) -> &[InputDeviceDescription] { self.inner.devices() }
    fn set_haptics(&mut self, id: InputDeviceId, low: f32, high: f32, duration: f32) {
        self.calls.lock().unwrap().push(UserRumbleCall::Start(id, low, high, duration));
    }
    fn stop_haptics(&mut self, id: InputDeviceId) { self.calls.lock().unwrap().push(UserRumbleCall::Stop(id)); }
    fn set_trigger_haptics(&mut self, id: InputDeviceId, left: f32, right: f32, duration: f32) {
        self.calls.lock().unwrap().push(UserRumbleCall::Triggers(id, left, right, duration));
    }
    fn set_trigger_effect(
        &mut self,
        id: InputDeviceId,
        trigger: crate::GamepadTrigger,
        effect: crate::InputTriggerEffect,
    ) {
        self.calls.lock().unwrap().push(UserRumbleCall::Effect(id, trigger, effect));
    }
    fn set_light_bar_color(&mut self, id: InputDeviceId, color: acacia_core::Color) {
        self.calls.lock().unwrap().push(UserRumbleCall::LightBar(id, color));
    }
}

type RumbleCalls = std::sync::Arc<std::sync::Mutex<Vec<UserRumbleCall>>>;

/// An input state whose primary user holds pad 10, with the calls its
/// provider receives.
fn rumble_state() -> (InputState, crate::InputUser, RumbleCalls) {
    let calls = RumbleCalls::default();
    let mut input = InputState::new();
    let inner = MockProvider::with_devices(user_test_devices());
    input.set_provider(Box::new(UserRumbleProvider { inner, calls: calls.clone() }));
    let user = input.primary_user();
    input.pair(user, InputDeviceId(10)).unwrap();
    (input, user, calls)
}

fn take_calls(calls: &RumbleCalls) -> Vec<UserRumbleCall> {
    std::mem::take(&mut *calls.lock().unwrap())
}

fn step_curve(keys: &[(f32, f32)]) -> acacia_curve::Curve<f32> {
    let keys = keys.iter().map(|&(time, value)| acacia_curve::CurveKey::new(time, value)).collect();
    acacia_curve::Curve::new(keys, acacia_curve::CurveInterpolation::Step)
}

#[test]
fn rumble_curves_play_each_poll_until_their_last_key() {
    let (mut input, user, calls) = rumble_state();
    let pad = InputDeviceId(10);
    let low = step_curve(&[(0.0, 1.0), (0.25, 0.5), (0.5, 0.0)]);
    let high = step_curve(&[(0.0, 0.25)]);
    input.rumble_curves(user, &low, &high).unwrap();
    assert_eq!(take_calls(&calls), [UserRumbleCall::Start(pad, 1.0, 0.25, 0.5)]);
    input.poll_tick(0.125).unwrap();
    assert_eq!(take_calls(&calls), [UserRumbleCall::Start(pad, 1.0, 0.25, 0.375)]);
    input.poll_tick(0.25).unwrap();
    assert_eq!(take_calls(&calls), [UserRumbleCall::Start(pad, 0.5, 0.25, 0.125)]);
    input.poll_tick(0.125).unwrap();
    assert_eq!(take_calls(&calls), [UserRumbleCall::Stop(pad)]);
    input.poll_tick(0.125).unwrap();
    assert!(take_calls(&calls).is_empty());
}

#[test]
fn rumble_curves_hold_a_spline_within_the_motor_range() {
    let (mut input, user, calls) = rumble_state();
    let hermite = |value: f32, slope: f32| {
        acacia_curve::Curve::new(
            vec![
                acacia_curve::CurveKey::hermite(0.0, value, slope, slope),
                acacia_curve::CurveKey::hermite(1.0, value, 0.0, 0.0),
            ],
            acacia_curve::CurveInterpolation::CubicHermite,
        )
    };
    input.rumble_curves(user, &hermite(1.0, 10.0), &hermite(0.0, -10.0)).unwrap();
    take_calls(&calls);
    input.poll_tick(0.25).unwrap();
    assert_eq!(take_calls(&calls), [UserRumbleCall::Start(InputDeviceId(10), 1.0, 0.0, 0.75)]);
}

#[test]
fn a_later_rumble_a_stop_a_removal_or_play_end_ends_the_curves() {
    let (mut input, user, calls) = rumble_state();
    let pad = InputDeviceId(10);
    let curve = step_curve(&[(0.0, 0.5), (1.0, 0.5)]);
    input.rumble_curves(user, &curve, &curve).unwrap();
    input.rumble(user, 0.25, 0.25, 1.0).unwrap();
    take_calls(&calls);
    input.poll_tick(0.25).unwrap();
    assert!(take_calls(&calls).is_empty());

    input.rumble_curves(user, &curve, &curve).unwrap();
    input.stop_rumble(user).unwrap();
    take_calls(&calls);
    input.poll_tick(0.25).unwrap();
    assert!(take_calls(&calls).is_empty());

    let second = input.add_user().unwrap();
    input.pair(second, InputDeviceId(11)).unwrap();
    input.rumble_curves(second, &curve, &curve).unwrap();
    input.rumble_curves(user, &curve, &curve).unwrap();
    input.remove_user(second).unwrap();
    take_calls(&calls);
    input.poll_tick(0.25).unwrap();
    assert_eq!(take_calls(&calls), [UserRumbleCall::Start(pad, 0.5, 0.5, 0.75)]);

    input.end_play();
    let user = input.primary_user();
    input.pair(user, pad).unwrap();
    take_calls(&calls);
    input.poll_tick(0.25).unwrap();
    assert!(take_calls(&calls).is_empty());
}

#[test]
fn rumble_curves_refuse_an_empty_curve_an_unfinite_time_or_a_value_off_the_motor_range() {
    let (mut input, user, calls) = rumble_state();
    let valid = step_curve(&[(0.0, 0.0), (1.0, 1.0)]);
    let empty = step_curve(&[]);
    let unfinite = step_curve(&[(0.0, 0.5), (f32::INFINITY, 0.5)]);
    let above = step_curve(&[(0.0, 0.5), (1.0, 1.25)]);
    let below = step_curve(&[(0.0, -0.25)]);
    for (low, high, error) in [
        (&empty, &valid, crate::InputRumbleError::InvalidCurve),
        (&valid, &empty, crate::InputRumbleError::InvalidCurve),
        (&unfinite, &valid, crate::InputRumbleError::InvalidCurve),
        (&above, &valid, crate::InputRumbleError::InvalidIntensity),
        (&valid, &below, crate::InputRumbleError::InvalidIntensity),
    ] {
        assert_eq!(input.rumble_curves(user, low, high), Err(error));
    }
    let gone = crate::InputUser::from_index(9).unwrap();
    assert_eq!(
        input.rumble_curves(gone, &valid, &valid),
        Err(crate::InputRumbleError::InvalidUser(crate::InputUserError::InvalidUser))
    );
    assert!(take_calls(&calls).is_empty());
    let single = step_curve(&[(0.0, 1.0)]);
    input.rumble_curves(user, &single, &single).unwrap();
    assert_eq!(take_calls(&calls), [UserRumbleCall::Stop(InputDeviceId(10))]);
}

#[test]
fn trigger_motors_effects_and_light_bar_reach_the_users_pads_once_valid() {
    use crate::InputRumbleError::{InvalidColor, InvalidIntensity, InvalidTriggerEffect};
    use crate::InputTriggerEffect::{Resistance, Weapon};
    let (mut input, user, calls) = rumble_state();
    let pad = InputDeviceId(10);
    let half = 0.5;
    for (left, right) in [(1.25, 0.5), (0.5, -0.25), (f32::NAN, 0.5)] {
        assert_eq!(input.rumble_triggers(user, left, right, half), Err(InvalidIntensity));
    }
    let broken = Weapon { start: 0.75, end: 0.25, strength: 0.5 };
    assert_eq!(input.set_trigger_effect(user, crate::GamepadTrigger::Left, broken), Err(InvalidTriggerEffect));
    for color in [
        acacia_core::Color::new(1.5, 0.0, 0.0, 1.0),
        acacia_core::Color::new(0.0, -0.5, 0.0, 1.0),
        acacia_core::Color::new(0.0, 0.0, 2.0, 1.0),
    ] {
        assert_eq!(input.set_light_bar_color(user, color), Err(InvalidColor));
    }
    assert!(take_calls(&calls).is_empty());

    let effect = Resistance { start: 0.25, strength: 1.0 };
    let color = acacia_core::Color::new(0.0, 0.5, 1.0, 0.0);
    input.rumble_triggers(user, 0.0, 1.0, half).unwrap();
    input.set_trigger_effect(user, crate::GamepadTrigger::Right, effect).unwrap();
    input.set_light_bar_color(user, color).unwrap();
    assert_eq!(
        take_calls(&calls),
        [
            UserRumbleCall::Triggers(pad, 0.0, 1.0, 0.5),
            UserRumbleCall::Effect(pad, crate::GamepadTrigger::Right, effect),
            UserRumbleCall::LightBar(pad, color),
        ]
    );
    let gone = crate::InputUser::from_index(9).unwrap();
    let user_error = Err(crate::InputRumbleError::InvalidUser(crate::InputUserError::InvalidUser));
    assert_eq!(input.rumble_triggers(gone, 0.5, 0.5, half), user_error);
    assert_eq!(input.set_trigger_effect(gone, crate::GamepadTrigger::Left, effect), user_error);
    assert_eq!(input.set_light_bar_color(gone, color), user_error);
}

#[test]
fn user_rumble_stops_at_play_exit_and_rejects_invalid_intensity() {
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut input = InputState::new();
    input.set_provider(Box::new(UserRumbleProvider { inner: MockProvider::with_devices(user_test_devices()), calls: calls.clone() }));
    let user = input.primary_user();
    input.pair(user, InputDeviceId(10)).unwrap();
    assert_eq!(input.rumble(user, f32::NAN, 0.5, 0.0), Err(crate::InputRumbleError::InvalidIntensity));
    for seconds in [-0.1, f64::NAN, f64::INFINITY] {
        assert_eq!(input.rumble(user, 0.5, 0.5, seconds), Err(crate::InputRumbleError::InvalidDuration));
        assert_eq!(input.rumble_triggers(user, 0.5, 0.5, seconds), Err(crate::InputRumbleError::InvalidDuration));
    }
    assert!(calls.lock().unwrap().is_empty());
    input.rumble(user, 0.25, 0.75, 0.5).unwrap();
    input.end_play();
    assert_eq!(*calls.lock().unwrap(), vec![UserRumbleCall::Start(InputDeviceId(10), 0.25, 0.75, 0.5), UserRumbleCall::Stop(InputDeviceId(10))]);
    input.stop_rumble(user).unwrap();
    assert_eq!(calls.lock().unwrap().len(), 2);
}

#[test]
fn trigger_effects_hold_positions_and_strengths_within_the_pull() {
    use crate::InputTriggerEffect::{Off, Resistance, Vibration, Weapon};
    let (mut input, user, calls) = rumble_state();
    let valid = [
        Off,
        Resistance { start: 0.0, strength: 1.0 },
        Resistance { start: 1.0, strength: 0.0 },
        Weapon { start: 0.0, end: 1.0, strength: 1.0 },
        Weapon { start: 0.25, end: 0.5, strength: 0.0 },
        Vibration { start: 0.0, amplitude: 1.0, frequency: 0.5 },
        Vibration { start: 1.0, amplitude: 0.0, frequency: 200.0 },
    ];
    for effect in valid {
        assert_eq!(input.set_trigger_effect(user, crate::GamepadTrigger::Left, effect), Ok(()), "{effect:?}");
    }
    assert_eq!(take_calls(&calls).len(), valid.len());
    let invalid = [
        Resistance { start: -0.1, strength: 0.5 },
        Resistance { start: 0.5, strength: 1.1 },
        Resistance { start: f32::NAN, strength: 0.5 },
        Weapon { start: 0.5, end: 0.5, strength: 0.5 },
        Weapon { start: -0.1, end: 0.5, strength: 0.5 },
        Weapon { start: 0.1, end: 1.1, strength: 0.5 },
        Weapon { start: 0.1, end: 0.5, strength: -0.5 },
        Vibration { start: 1.5, amplitude: 0.5, frequency: 10.0 },
        Vibration { start: 0.5, amplitude: 1.5, frequency: 10.0 },
        Vibration { start: 0.5, amplitude: 0.5, frequency: 0.0 },
        Vibration { start: 0.5, amplitude: 0.5, frequency: f32::INFINITY },
    ];
    for effect in invalid {
        let result = input.set_trigger_effect(user, crate::GamepadTrigger::Right, effect);
        assert_eq!(result, Err(crate::InputRumbleError::InvalidTriggerEffect), "{effect:?}");
    }
    assert!(take_calls(&calls).is_empty());
}

#[test]
fn rumble_off_checks_each_call_but_reaches_no_device_and_stops_what_plays() {
    use UserRumbleCall::{LightBar, Start, Stop};
    let (mut input, user, calls) = rumble_state();
    let second = input.add_user().unwrap();
    input.pair(second, InputDeviceId(11)).unwrap();
    let half = 0.5;
    let curve = step_curve(&[(0.0, 0.5), (1.0, 0.5)]);
    input.rumble_curves(user, &curve, &curve).unwrap();
    take_calls(&calls);
    assert!(input.rumble_enabled());
    input.set_rumble_enabled(false);
    assert!(!input.rumble_enabled());
    let stopped = take_calls(&calls);
    assert_eq!(stopped.len(), 2);
    assert!(stopped.contains(&Stop(InputDeviceId(10))) && stopped.contains(&Stop(InputDeviceId(11))));
    input.poll_tick(0.25).unwrap();
    assert!(take_calls(&calls).is_empty());

    let pad = InputDeviceId(10);
    let effect = crate::InputTriggerEffect::Resistance { start: 0.0, strength: 1.0 };
    let color = acacia_core::Color::new(0.0, 0.5, 1.0, 1.0);
    assert_eq!(input.rumble(user, 1.5, 0.0, half), Err(crate::InputRumbleError::InvalidIntensity));
    let gone = crate::InputUser::from_index(9).unwrap();
    let user_error = Err(crate::InputRumbleError::InvalidUser(crate::InputUserError::InvalidUser));
    assert_eq!(input.rumble_triggers(gone, 0.5, 0.5, half), user_error);
    input.rumble(user, 0.5, 0.5, half).unwrap();
    input.rumble_triggers(user, 0.5, 0.5, half).unwrap();
    input.rumble_curves(user, &curve, &curve).unwrap();
    input.set_trigger_effect(user, crate::GamepadTrigger::Left, effect).unwrap();
    input.set_light_bar_color(user, color).unwrap();
    assert_eq!(take_calls(&calls), [LightBar(pad, color)]);
    input.poll_tick(0.25).unwrap();
    assert!(take_calls(&calls).is_empty());

    input.set_rumble_enabled(true);
    assert!(take_calls(&calls).is_empty());
    input.rumble(user, 0.5, 0.25, half).unwrap();
    assert_eq!(take_calls(&calls), [Start(pad, 0.5, 0.25, 0.5)]);
}

#[test]
fn rumble_strength_scales_motors_trigger_motors_curves_and_effects_but_not_the_light_bar() {
    use crate::InputTriggerEffect::{Off, Resistance, Vibration, Weapon};
    use UserRumbleCall::{Effect, LightBar, Start, Triggers};
    let (mut input, user, calls) = rumble_state();
    let pad = InputDeviceId(10);
    let half = 0.5;
    for strength in [-0.25, 1.5, f32::NAN] {
        assert_eq!(input.set_rumble_strength(strength), Err(crate::InputRumbleError::InvalidIntensity));
    }
    assert_eq!(input.rumble_strength(), 1.0);
    input.set_rumble_strength(0.5).unwrap();
    assert_eq!(input.rumble_strength(), 0.5);
    input.rumble(user, 1.0, 0.5, half).unwrap();
    input.rumble_triggers(user, 0.25, 1.0, half).unwrap();
    let trigger = crate::GamepadTrigger::Right;
    let effects = [
        Off,
        Resistance { start: 0.25, strength: 1.0 },
        Weapon { start: 0.25, end: 0.75, strength: 0.5 },
        Vibration { start: 0.5, amplitude: 1.0, frequency: 40.0 },
    ];
    for effect in effects {
        input.set_trigger_effect(user, trigger, effect).unwrap();
    }
    let color = acacia_core::Color::new(1.0, 1.0, 1.0, 1.0);
    input.set_light_bar_color(user, color).unwrap();
    assert_eq!(
        take_calls(&calls),
        [
            Start(pad, 0.5, 0.25, 0.5),
            Triggers(pad, 0.125, 0.5, 0.5),
            Effect(pad, trigger, Off),
            Effect(pad, trigger, Resistance { start: 0.25, strength: 0.5 }),
            Effect(pad, trigger, Weapon { start: 0.25, end: 0.75, strength: 0.25 }),
            Effect(pad, trigger, Vibration { start: 0.5, amplitude: 0.5, frequency: 40.0 }),
            LightBar(pad, color),
        ]
    );

    let curve = step_curve(&[(0.0, 1.0), (1.0, 1.0)]);
    input.rumble_curves(user, &curve, &curve).unwrap();
    assert_eq!(take_calls(&calls), [Start(pad, 0.5, 0.5, 1.0)]);
    input.set_rumble_strength(0.25).unwrap();
    input.poll_tick(0.5).unwrap();
    assert_eq!(take_calls(&calls), [Start(pad, 0.25, 0.25, 0.5)]);

    input.set_rumble_enabled(false);
    input.end_play();
    assert!(input.rumble_enabled());
    assert_eq!(input.rumble_strength(), 1.0);
}
