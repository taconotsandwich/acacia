//! The raw-control path, exercised in both feature configurations.
//!
//! This is the contract `input_maps = false` rests on: a game that interns a
//! control path and reads `raw_state` observes the same behaviour whether or
//! not the action-map layer is compiled in. Every other test module in this
//! crate needs `action-maps`, so without these the no-default-features build
//! would ship untested.

#[cfg(not(feature = "gilrs"))]
use acacia_core::Vector2;

use crate::plugin::{Input, InputState};
use crate::provider::{InputDeviceDescription, InputProvider, MockProvider, QueuedInputEvent, RawInputEvent};
use crate::raw::TextInputEvent;
use crate::types::InputValue;
use crate::{ControlId, ControlPathInterner, InputDeviceId, Key, Keyboard};

/// Emits one scripted batch of raw events on the first poll, then nothing.
struct ScriptedProvider {
    batches: Vec<Vec<QueuedInputEvent>>,
    devices: Vec<InputDeviceDescription>,
}

impl ScriptedProvider {
    fn new(batches: Vec<Vec<QueuedInputEvent>>) -> Self {
        Self {
            batches,
            devices: vec![InputDeviceDescription {
                id: InputDeviceId(1),
                layout: "Keyboard".into(),
                name: "Scripted".to_string(),
                platform_user: None,
                controls: Vec::new(),
            }],
        }
    }
}

impl InputProvider for ScriptedProvider {
    fn poll(
        &mut self,
        events: &mut Vec<RawInputEvent>,
        _text_events: &mut Vec<TextInputEvent>,
        controls: &mut ControlPathInterner,
    ) {
        if self.batches.is_empty() {
            return;
        }
        events.extend(self.batches.remove(0).into_iter().map(|event| event.intern(controls)));
    }

    fn devices(&self) -> &[InputDeviceDescription] {
        &self.devices
    }

    fn set_haptics(&mut self, _device_id: InputDeviceId, _low: f32, _high: f32, _duration_secs: f32) {}

    fn stop_haptics(&mut self, _device_id: InputDeviceId) {}
}

fn key_event(path: &str, down: bool) -> QueuedInputEvent {
    QueuedInputEvent {
        device_id: InputDeviceId(1),
        control_path: path.to_owned().into(),
        value: InputValue::Button(down),
    }
}

#[test]
fn poll_tick_carries_a_provider_event_into_raw_state() {
    let mut input = InputState::new();
    input.add_provider(Box::new(ScriptedProvider::new(vec![vec![key_event(
        "Keyboard/Space",
        true,
    )]])));

    input.poll_tick(1.0 / 60.0).expect("raw poll never rejects");

    let space = ControlId(input.interner.intern("Keyboard/Space"));
    assert!(input.raw_state.keyboard.is_down(space));
    assert!(input.raw_state.keyboard.is_held(space));
    assert_eq!(
        input.device_control_value(InputDeviceId(1), space),
        InputValue::Button(true)
    );
    assert_eq!(
        crate::raw_control::resolve_control_value("Keyboard/Space", &input.raw_state, &input.interner),
        InputValue::Button(true)
    );
}

#[test]
fn poll_tick_carries_text_composition_lifecycle() {
    let mut provider = MockProvider::new();
    provider.enqueue_text(TextInputEvent::CompositionEnabled);
    provider.enqueue_text(TextInputEvent::Preedit {
        text: "ni".to_owned(),
        selection: Some((2, 2)),
    });
    provider.enqueue_text(TextInputEvent::Commit("你".to_owned()));

    let mut input = InputState::new();
    input.add_provider(Box::new(provider));
    input.poll_tick(1.0 / 60.0).expect("raw poll never rejects");

    assert_eq!(input.raw_state.keyboard.text_this_frame(), "你");
    assert_eq!(input.raw_state.keyboard.text_events_this_frame().len(), 3);
    assert!(input.raw_state.keyboard.composition().preedit.is_empty());
    assert!(input.raw_state.keyboard.composition().enabled);
}

#[test]
fn a_press_reads_down_for_exactly_one_frame_then_stays_held() {
    let mut input = InputState::new();
    input.add_provider(Box::new(ScriptedProvider::new(vec![
        vec![key_event("Keyboard/ArrowLeft", true)],
        Vec::new(),
    ])));

    input.poll_tick(1.0 / 60.0).unwrap();
    let left = ControlId(input.interner.intern("Keyboard/ArrowLeft"));
    assert!(input.raw_state.keyboard.is_down(left));

    input.poll_tick(1.0 / 60.0).unwrap();
    assert!(!input.raw_state.keyboard.is_down(left), "is_down is a one-frame edge");
    assert!(
        input.raw_state.keyboard.is_held(left),
        "the key is still down, so it stays held"
    );
}

#[test]
fn a_release_event_clears_the_held_set() {
    let mut input = InputState::new();
    input.add_provider(Box::new(ScriptedProvider::new(vec![
        vec![key_event("Keyboard/KeyR", true)],
        vec![key_event("Keyboard/KeyR", false)],
    ])));

    input.poll_tick(1.0 / 60.0).unwrap();
    let restart = ControlId(input.interner.intern("Keyboard/KeyR"));
    assert!(input.raw_state.keyboard.is_held(restart));

    input.poll_tick(1.0 / 60.0).unwrap();
    assert!(!input.raw_state.keyboard.is_held(restart));
    assert!(input.raw_state.keyboard.is_up(restart));
}

#[test]
fn drive_keyboard_held_needs_no_action_map() {
    let mut input = InputState::new();

    input.drive_keyboard_held(&["Space", "ArrowUp"]);
    let space = ControlId(input.interner.intern("Keyboard/Space"));
    let up = ControlId(input.interner.intern("Keyboard/ArrowUp"));
    assert!(input.raw_state.keyboard.is_down(space));
    assert!(input.raw_state.keyboard.is_down(up));

    // Dropping ArrowUp releases it while Space stays held with no new edge.
    input.drive_keyboard_held(&["Space"]);
    assert!(input.raw_state.keyboard.is_held(space));
    assert!(!input.raw_state.keyboard.is_down(space));
    assert!(!input.raw_state.keyboard.is_held(up));
    assert!(input.raw_state.keyboard.is_up(up));
}

#[test]
fn the_frame_clock_advances_once_per_tick() {
    let mut input = InputState::new();
    input.add_provider(Box::new(ScriptedProvider::new(Vec::new())));
    assert_eq!(input.frame, 0);

    input.poll_tick(1.0 / 60.0).unwrap();
    input.poll_tick(1.0 / 60.0).unwrap();

    assert_eq!(input.frame, 2);
    assert!((input.time - 2.0 * (1.0 / 60.0)).abs() < f64::EPSILON);
}

#[test]
fn interning_is_stable_across_calls() {
    let mut input = InputState::new();
    let first = input.interner.intern("Keyboard/Space");
    let second = input.interner.intern("Keyboard/Space");
    assert_eq!(first, second);
    assert_ne!(first, input.interner.intern("Keyboard/ArrowUp"));
}

#[cfg(not(feature = "gilrs"))]
#[test]
fn input_plugin_without_gamepad_keeps_keyboard_mouse_and_touch_polling() {
    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(crate::InputPlugin);
    let mut devices = MockProvider::with_keyboard_and_mouse().devices().to_vec();
    devices.push(InputDeviceDescription {
        id: InputDeviceId(2),
        layout: "TouchScreen".into(),
        name: "Test touch".into(),
        platform_user: None,
        controls: Vec::new(),
    });
    let mut provider = MockProvider::with_devices(devices);
    for (path, value) in [
        ("Keyboard/Space", InputValue::Button(true)),
        ("Mouse/LeftButton", InputValue::Button(true)),
        (
            "TouchScreen/Finger0/Position",
            InputValue::Vector2(Vector2::new(120.0, 240.0)),
        ),
        ("TouchScreen/Finger0/Phase", InputValue::Axis(1.0)),
    ] {
        provider.enqueue(QueuedInputEvent {
            device_id: match path.split('/').next().unwrap() {
                "Keyboard" => InputDeviceId(0),
                "Mouse" => InputDeviceId(1),
                "TouchScreen" => InputDeviceId(2),
                _ => unreachable!("fixture uses only the declared layouts"),
            },
            control_path: path.to_owned().into(),
            value,
        });
    }
    InputState::of_mut(&mut app.world.resource_mut::<Input>()).add_provider(Box::new(provider));
    app.update();
    let input_res = app.world.resource::<Input>();
    let input = InputState::of(&input_res);
    let space = ControlId(input.interner.lookup("Keyboard/Space").unwrap());
    let left = ControlId(input.interner.lookup("Mouse/LeftButton").unwrap());
    assert!(input.raw_state.keyboard.is_down(space));
    assert!(input.raw_state.mouse.is_down(left));
    assert_eq!(input.raw_state.touch.touch_count, 1);
    assert_eq!(input.raw_state.touch.primary_position(), [120.0, 240.0]);
}

fn keyboard_input(batches: Vec<Vec<QueuedInputEvent>>) -> Input {
    let mut input = Input::new();
    input.state.add_provider(Box::new(ScriptedProvider::new(batches)));
    input
}

/// Polls one frame and reads `key` as (started, pressed, canceled).
fn poll_key(input: &mut Input, key: Key) -> (bool, bool, bool) {
    input.state.poll_tick(1.0 / 60.0).expect("raw poll never rejects");
    let keyboard = Keyboard::current(input);
    (
        keyboard.started_this_frame(key),
        keyboard.is_pressed(key),
        keyboard.canceled_this_frame(key),
    )
}

#[test]
fn the_keyboard_reads_a_key_through_press_hold_and_release() {
    let mut input = keyboard_input(vec![
        vec![key_event("Keyboard/Space", true)],
        Vec::new(),
        vec![key_event("Keyboard/Space", false)],
        Vec::new(),
    ]);

    assert_eq!(poll_key(&mut input, Key::Space), (true, true, false));
    assert_eq!(poll_key(&mut input, Key::Space), (false, true, false));
    assert_eq!(poll_key(&mut input, Key::Space), (false, false, true));
    assert_eq!(poll_key(&mut input, Key::Space), (false, false, false));
}

#[test]
fn a_tap_within_one_frame_reads_started_and_canceled() {
    let mut input = keyboard_input(vec![vec![
        key_event("Keyboard/Enter", true),
        key_event("Keyboard/Enter", false),
    ]]);

    assert_eq!(poll_key(&mut input, Key::Enter), (true, false, true));
}

#[test]
fn a_key_no_provider_reported_reads_up() {
    let mut input = keyboard_input(vec![vec![key_event("Keyboard/KeyA", true)]]);

    assert_eq!(poll_key(&mut input, Key::KeyB), (false, false, false));
}

#[test]
fn the_keyboard_is_available_while_a_provider_lists_one() {
    let mut input = Input::new();
    assert!(!Keyboard::current(&input).is_available());

    let devices = MockProvider::with_keyboard_and_mouse().devices().to_vec();
    let mouse = devices.iter().find(|device| device.layout == "Mouse").unwrap().clone();
    input
        .state
        .add_provider(Box::new(MockProvider::with_devices(vec![mouse])));
    assert!(!Keyboard::current(&input).is_available(), "a mouse is no keyboard");

    input.state.add_provider(Box::new(ScriptedProvider::new(Vec::new())));
    assert!(Keyboard::current(&input).is_available());
}
