use super::*;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum MotorCall {
    /// A pad, the motor and the effect made for it.
    Create(u32, haptics::Motor, u32),
    /// An effect, its magnitude and how long it plays.
    Play(u32, u16, gilrs::ff::Ticks),
    Stop(u32),
}

/// Motors that turn nothing and record what they were asked. Effects are
/// numbered from 0 as they are made.
#[derive(Default)]
pub(super) struct RecordingMotors {
    pub(super) calls: Arc<Mutex<Vec<MotorCall>>>,
    /// The pads that have no force feedback.
    pub(super) still: Vec<u32>,
    made: u32,
}

impl haptics::MotorBackend<u32> for RecordingMotors {
    type Effect = u32;

    fn create(&mut self, pad: u32, motor: haptics::Motor) -> Option<u32> {
        if self.still.contains(&pad) {
            return None;
        }
        let effect = self.made;
        self.made += 1;
        self.calls.lock().unwrap().push(MotorCall::Create(pad, motor, effect));
        Some(effect)
    }

    fn play(&mut self, effect: &u32, magnitude: u16, play_for: gilrs::ff::Ticks) {
        self.calls
            .lock()
            .unwrap()
            .push(MotorCall::Play(*effect, magnitude, play_for));
    }

    fn stop(&mut self, effect: &u32) {
        self.calls.lock().unwrap().push(MotorCall::Stop(*effect));
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum OutputCall {
    Connect(InputDeviceId, u16, u16),
    Disconnect(InputDeviceId),
    TriggerEffect(InputDeviceId, GamepadTrigger, InputTriggerEffect),
    LightBar(InputDeviceId, Color),
    Stop(InputDeviceId),
}

/// An output backend that records what it was asked and answers every
/// request with `has_outputs`.
pub(super) struct RecordingOutputs {
    pub(super) calls: Arc<Mutex<Vec<OutputCall>>>,
    pub(super) has_outputs: bool,
}

impl outputs::PadOutputBackend for RecordingOutputs {
    fn connect(&mut self, device: InputDeviceId, vendor: u16, product: u16) {
        self.calls
            .lock()
            .unwrap()
            .push(OutputCall::Connect(device, vendor, product));
    }

    fn disconnect(&mut self, device: InputDeviceId) {
        self.calls.lock().unwrap().push(OutputCall::Disconnect(device));
    }

    fn set_trigger_effect(
        &mut self,
        device: InputDeviceId,
        trigger: GamepadTrigger,
        effect: InputTriggerEffect,
    ) -> bool {
        self.calls
            .lock()
            .unwrap()
            .push(OutputCall::TriggerEffect(device, trigger, effect));
        self.has_outputs
    }

    fn set_light_bar_color(&mut self, device: InputDeviceId, color: Color) -> bool {
        self.calls.lock().unwrap().push(OutputCall::LightBar(device, color));
        self.has_outputs
    }

    fn stop(&mut self, device: InputDeviceId) {
        self.calls.lock().unwrap().push(OutputCall::Stop(device));
    }
}

/// A provider put together as `GilrsProvider` is, over pads that need no
/// gilrs device and motors that record.
#[cfg(feature = "action-maps")]
pub(super) struct PadProvider {
    pub(super) pads: Pads<u32>,
    pub(super) haptics: haptics::PadHaptics<u32>,
    pub(super) motors: RecordingMotors,
}

#[cfg(feature = "action-maps")]
impl PadProvider {
    pub(super) fn new(output_backend: Option<Box<dyn outputs::PadOutputBackend>>) -> Self {
        Self {
            pads: Pads::new(),
            haptics: haptics::PadHaptics::new(output_backend),
            motors: RecordingMotors::default(),
        }
    }

    /// Registers a pad as a connect event does and returns its device.
    pub(super) fn connect(&mut self, pad: u32, ids: Option<(u16, u16)>) -> InputDeviceId {
        self.pads
            .connect(pad, "Test pad".to_string(), GamepadModel::Generic, ids);
        self.haptics.sync(&mut self.motors, &mut self.pads);
        self.pads.ids[&pad]
    }
}

#[cfg(feature = "action-maps")]
impl InputProvider for PadProvider {
    fn poll(&mut self, _: &mut Vec<RawInputEvent>, _: &mut Vec<TextInputEvent>, _: &mut ControlPathInterner) {
        self.haptics.sync(&mut self.motors, &mut self.pads);
    }

    fn devices(&self) -> &[InputDeviceDescription] {
        &self.pads.devices
    }

    fn set_haptics(&mut self, device_id: InputDeviceId, low: f32, high: f32, duration_secs: f32) {
        self.haptics
            .set_motors(&mut self.motors, &self.pads, device_id, (low, high), duration_secs);
    }

    fn stop_haptics(&mut self, device_id: InputDeviceId) {
        self.haptics.stop(&mut self.motors, device_id);
    }

    fn set_trigger_haptics(&mut self, device_id: InputDeviceId, _left: f32, _right: f32, _duration_secs: f32) {
        self.haptics.set_trigger_haptics(device_id);
    }

    fn set_trigger_effect(&mut self, device_id: InputDeviceId, trigger: GamepadTrigger, effect: InputTriggerEffect) {
        self.haptics.set_trigger_effect(device_id, trigger, effect);
    }

    fn set_light_bar_color(&mut self, device_id: InputDeviceId, color: Color) {
        self.haptics.set_light_bar_color(device_id, color);
    }
}

pub(super) fn take<T>(calls: &Arc<Mutex<Vec<T>>>) -> Vec<T> {
    std::mem::take(&mut *calls.lock().unwrap())
}

/// The rumble curve check: each poll's sample retunes the effects the pad
/// already plays, and nothing stops them until the curves end.
#[cfg(feature = "action-maps")]
#[test]
fn rumble_curves_retune_a_pads_motors_each_poll_and_stop_them_at_the_end() {
    use MotorCall::{Create, Play, Stop};
    use gilrs::ff::Ticks;
    use haptics::Motor::{Strong, Weak};
    let mut provider = PadProvider::new(None);
    let pad = provider.connect(7, None);
    let calls = provider.motors.calls.clone();
    let mut input = crate::engine::InputState::new();
    input.set_provider(Box::new(provider));
    let user = input.primary_user();
    input.pair(user, pad).unwrap();
    let step = |keys: &[(f32, f32)]| {
        let keys = keys
            .iter()
            .map(|&(time, value)| acacia_curve::CurveKey::new(time, value))
            .collect();
        acacia_curve::Curve::new(keys, acacia_curve::CurveInterpolation::Step).unwrap()
    };

    let low = step(&[(0.0, 1.0), (0.25, 0.5), (0.5, 0.0)]);
    let high = step(&[(0.0, 0.25)]);
    input.rumble_curves(user, &low, &high).unwrap();
    assert_eq!(
        take(&calls),
        [
            Create(7, Strong, 0),
            Create(7, Weak, 1),
            Play(0, u16::MAX, Ticks::from_ms(500)),
            Play(1, 16_383, Ticks::from_ms(500)),
        ]
    );
    input.poll_tick(0.125).unwrap();
    assert_eq!(
        take(&calls),
        [
            Play(0, u16::MAX, Ticks::from_ms(375)),
            Play(1, 16_383, Ticks::from_ms(375))
        ]
    );
    input.poll_tick(0.25).unwrap();
    assert_eq!(
        take(&calls),
        [
            Play(0, 32_767, Ticks::from_ms(125)),
            Play(1, 16_383, Ticks::from_ms(125))
        ]
    );
    input.poll_tick(0.125).unwrap();
    assert_eq!(take(&calls), [Stop(0), Stop(1)]);
    input.poll_tick(0.125).unwrap();
    assert!(take(&calls).is_empty());

    input.rumble_curves(user, &high, &high).unwrap();
    assert_eq!(
        take(&calls),
        [Stop(0), Stop(1)],
        "a curve of one key has no length to play"
    );
    let held = step(&[(0.0, 0.5), (1.0, 0.5)]);
    input.rumble_curves(user, &held, &held).unwrap();
    assert_eq!(
        take(&calls),
        [
            Play(0, 32_767, Ticks::from_ms(1000)),
            Play(1, 32_767, Ticks::from_ms(1000))
        ],
        "the pad's effects are made once and played again"
    );
}

/// A build without an output backend, as one without `hid-haptics` is: every
/// trigger and light bar request goes through and changes nothing.
#[cfg(feature = "action-maps")]
#[test]
fn requests_for_outputs_no_backend_drives_pass_through_the_input_state_without_failing() {
    let mut provider = PadProvider::new(None);
    let pad = provider.connect(7, Some((0x054C, 0x0CE6)));
    let calls = provider.motors.calls.clone();
    let mut input = crate::engine::InputState::new();
    input.set_provider(Box::new(provider));
    let user = input.primary_user();
    input.pair(user, pad).unwrap();
    let half = std::time::Duration::from_millis(500);
    let effect = InputTriggerEffect::Resistance {
        start: 0.25,
        strength: 1.0,
    };

    for _ in 0..2 {
        assert_eq!(input.rumble_triggers(user, 0.5, 0.5, half), Ok(()));
        assert_eq!(input.set_trigger_effect(user, GamepadTrigger::Left, effect), Ok(()));
        assert_eq!(input.set_light_bar_color(user, Color::new(1.0, 0.0, 0.0, 1.0)), Ok(()));
    }
    assert_eq!(input.stop_rumble(user), Ok(()));
    assert!(
        take(&calls).is_empty(),
        "no motor moves for a trigger or light bar request"
    );
}

#[test]
fn mapped_gilrs_controls_are_declared_with_matching_value_kinds() {
    let device = InputDeviceDescription {
        id: InputDeviceId(100),
        layout: "Gamepad".into(),
        name: "Gamepad".to_string(),
        platform_user: None,
        controls: gamepad_controls(),
    };
    let controls = device
        .controls
        .iter()
        .map(|control| (control.name.as_ref(), control.binding_kind))
        .collect::<std::collections::HashMap<_, _>>();

    for button in [
        gilrs::Button::South,
        gilrs::Button::East,
        gilrs::Button::North,
        gilrs::Button::West,
        gilrs::Button::LeftTrigger,
        gilrs::Button::RightTrigger,
        gilrs::Button::Select,
        gilrs::Button::Start,
        gilrs::Button::LeftThumb,
        gilrs::Button::RightThumb,
        gilrs::Button::DPadUp,
        gilrs::Button::DPadDown,
        gilrs::Button::DPadLeft,
        gilrs::Button::DPadRight,
        gilrs::Button::Mode,
    ] {
        let name = map_button(button).unwrap().strip_prefix("Gamepad/").unwrap();
        assert_eq!(controls.get(name), Some(&InputControlBindingKind::Button));
    }

    for axis in [
        gilrs::Axis::LeftStickX,
        gilrs::Axis::LeftStickY,
        gilrs::Axis::RightStickX,
        gilrs::Axis::RightStickY,
        gilrs::Axis::LeftZ,
        gilrs::Axis::RightZ,
        gilrs::Axis::DPadX,
        gilrs::Axis::DPadY,
    ] {
        let name = map_axis(axis).unwrap().strip_prefix("Gamepad/").unwrap();
        assert_eq!(controls.get(name), Some(&InputControlBindingKind::Axis));
    }

    #[cfg(feature = "action-maps")]
    {
        let mut controls = ControlPathInterner::new();
        let events = [
            ("Gamepad/South", InputValue::Bool(true)),
            ("Gamepad/LeftStickX", InputValue::Axis(0.5)),
            ("Gamepad/DpadX", InputValue::Axis(1.0)),
        ]
        .map(|(path, value)| RawInputEvent {
            device_id: InputDeviceId(100),
            control: ControlId(controls.intern(path)),
            value,
        });
        crate::provider_conformance::assert_events_match_descriptors(&[device], &events, &controls, None);
    }
}

#[test]
fn analog_triggers_do_not_emit_button_values_on_axis_controls() {
    assert_eq!(map_button(gilrs::Button::LeftTrigger2), None);
    assert_eq!(map_button(gilrs::Button::RightTrigger2), None);
}

#[test]
fn events_in_the_connect_poll_carry_the_new_pad() {
    let mut pads = Pads::<u32>::new();
    let mut events = Vec::new();
    let mut controls = ControlPathInterner::new();
    pads.map_poll(
        [
            (
                7,
                PadEvent::Connected {
                    name: "Pad".to_string(),
                    model: GamepadModel::Generic,
                    ids: None,
                },
            ),
            (7, PadEvent::Button(gilrs::Button::South, true)),
            (7, PadEvent::Axis(gilrs::Axis::LeftStickX, 0.5)),
            (9, PadEvent::Button(gilrs::Button::East, true)),
        ],
        &mut events,
        &mut controls,
    );

    let pad = pads.devices[0].id;
    let mapped: Vec<(InputDeviceId, &str)> = events
        .iter()
        .map(|event| (event.device_id, controls.resolve(event.control.0).unwrap()))
        .collect();
    assert_eq!(
        mapped,
        [(pad, "Gamepad/South"), (pad, "Gamepad/LeftStickX")],
        "a pad's first events carry its own handle, and a pad never connected maps nothing"
    );
}

#[test]
fn gamepad_model_uses_the_mapped_or_os_name() {
    for (name, os_name, model) in [
        ("Xbox Controller", "", GamepadModel::Xbox),
        ("DualSense Wireless Controller", "", GamepadModel::PlayStation),
        ("Switch Pro Controller", "", GamepadModel::Switch),
        (
            "Controller",
            "Sony Interactive Entertainment Wireless Controller",
            GamepadModel::PlayStation,
        ),
        ("Controller", "", GamepadModel::Generic),
    ] {
        assert_eq!(model_from_names(name, os_name), model);
    }
    let mut pads = Pads::<u32>::new();
    pads.connect(1, "Test pad".to_string(), GamepadModel::Switch, None);
    let device = pads.devices[0].id;
    assert_eq!(pads.models.get(&device), Some(&GamepadModel::Switch));
    pads.disconnect(1);
    assert!(!pads.models.contains_key(&device));
}

#[test]
fn trigger_button_changed_drives_the_trigger_axis() {
    let mut pads = Pads::<u32>::new();
    pads.connect(1, "Test pad".to_string(), GamepadModel::Generic, None);
    let mut events = Vec::new();
    let mut controls = ControlPathInterner::new();
    for (button, path) in [
        (gilrs::Button::LeftTrigger2, "Gamepad/LeftTrigger"),
        (gilrs::Button::RightTrigger2, "Gamepad/RightTrigger"),
    ] {
        for value in [0.25, 0.75, 0.0] {
            let mapped = button_changed(button, value).map(|event| (1, event));
            pads.map_poll(mapped, &mut events, &mut controls);
            let event = events.last().expect("a trigger value emits an axis event");
            assert_eq!(controls.resolve(event.control.0), Some(path));
            assert_eq!(event.device_id, pads.devices[0].id);
            assert_eq!(event.value, InputValue::Axis(value));
        }
    }
    assert!(button_changed(gilrs::Button::South, 0.5).is_none());
}

#[cfg(feature = "action-maps")]
#[test]
fn builtin_pad_is_a_gamepad_layout_device() {
    let mut pads = Pads::<u32>::new();
    pads.connect(1, "Pad".to_string(), GamepadModel::Generic, None);
    let pad = &pads.devices[0];
    let layouts = crate::layouts::builtin_layouts();
    let layout = layouts.get(&pad.layout).expect("the pad names a built-in layout");

    assert!(layout.is("Gamepad"));
    assert_eq!(layout.declaration_errors(pad), Vec::<String>::new());
}

#[test]
fn playstation_pad_names_south_cross() {
    let mut pads = Pads::<u32>::new();
    pads.connect(1, "DualSense".to_string(), GamepadModel::PlayStation, None);
    pads.connect(2, "Xbox".to_string(), GamepadModel::Xbox, None);
    pads.connect(3, "Pad".to_string(), GamepadModel::Generic, None);
    let [playstation, xbox, generic] = [0, 1, 2].map(|index| pads.devices[index].id);

    assert_eq!(pads.label(playstation, "Gamepad/South"), Some("Cross"));
    assert_eq!(pads.label(playstation, "Gamepad/East"), Some("Circle"));
    assert_eq!(pads.label(xbox, "Gamepad/South"), Some("A"));
    assert_eq!(pads.label(generic, "Gamepad/South"), None);
    assert_eq!(pads.label(playstation, "Gamepad/LeftStickX"), None);
    assert_eq!(pads.label(playstation, "Keyboard/KeyS"), None);
}

#[test]
fn a_provider_without_haptics_runs_no_force_feedback_worker() {
    let mut provider = GilrsProvider::without_haptics().expect("gilrs initializes without connected gamepads");

    let effect = gilrs::ff::EffectBuilder::new().finish(provider.gilrs.get_mut().unwrap());

    assert!(effect.is_err(), "a provider that moves no motor took an effect");
}

#[test]
fn polling_removes_orphaned_effects_and_keeps_registered_pads_effects() {
    let mut provider = GilrsProvider::new().expect("gilrs initializes without connected gamepads");
    let orphan = InputDeviceId(u32::MAX);
    let registered = InputDeviceId(u32::MAX - 1);
    for device in [orphan, registered] {
        let effects = [(); 2].map(|()| {
            gilrs::ff::EffectBuilder::new()
                .finish(provider.gilrs.get_mut().unwrap())
                .expect("an effect with no attached devices needs no force-feedback hardware")
        });
        provider.haptics.effects.insert(device, effects);
    }
    provider.pads.models.insert(registered, GamepadModel::Generic);

    provider.poll(&mut Vec::new(), &mut Vec::new(), &mut ControlPathInterner::new());

    assert!(!provider.haptics.effects.contains_key(&orphan));
    assert!(provider.haptics.effects.contains_key(&registered));
    assert_eq!(provider.haptics.effects.len(), 1);
    provider.stop_haptics(registered);
    assert_eq!(
        provider.haptics.effects.len(),
        1,
        "a stopped pad keeps its effects for its next rumble"
    );
}
