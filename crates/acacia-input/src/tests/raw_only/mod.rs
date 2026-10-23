//! The raw-control path, exercised in both feature configurations.
//!
//! This is the contract `input_maps = false` rests on: a game that interns a
//! control path and reads `raw_state` observes the same behaviour whether or
//! not the action-map layer is compiled in. Every other test module in this
//! crate needs `action-maps`, so without these the no-default-features build
//! would ship untested.

use crate::plugin::InputResource;
use crate::provider::{DeviceInfo, InputProvider, MockProvider, QueuedInputEvent, RawInputEvent};
use crate::raw::TextInputEvent;
use crate::types::ActionValue;
use crate::{ControlId, ControlPathInterner, DeviceId};

/// Emits one scripted batch of raw events on the first poll, then nothing.
struct ScriptedProvider {
    batches: Vec<Vec<QueuedInputEvent>>,
    devices: Vec<DeviceInfo>,
}

impl ScriptedProvider {
    fn new(batches: Vec<Vec<QueuedInputEvent>>) -> Self {
        Self {
            batches,
            devices: vec![DeviceInfo {
                id: DeviceId(1),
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
        events.extend(
            self.batches
                .remove(0)
                .into_iter()
                .map(|event| event.intern(controls)),
        );
    }

    fn devices(&self) -> &[DeviceInfo] {
        &self.devices
    }

    fn set_haptics(&mut self, _device_id: DeviceId, _low: f32, _high: f32, _duration_secs: f32) {}

    fn stop_haptics(&mut self, _device_id: DeviceId) {}
}

fn key_event(path: &str, down: bool) -> QueuedInputEvent {
    QueuedInputEvent {
        device_id: DeviceId(1),
        control_path: path.to_owned().into(),
        value: ActionValue::Bool(down),
    }
}

#[test]
fn poll_tick_carries_a_provider_event_into_raw_state() {
    let mut input = InputResource::new();
    input.add_provider(Box::new(ScriptedProvider::new(vec![vec![key_event(
        "Keyboard/Space",
        true,
    )]])));

    input.poll_tick(1.0 / 60.0).expect("raw poll never rejects");

    let space = ControlId(input.interner.intern("Keyboard/Space"));
    assert!(input.raw_state.keyboard.is_down(space));
    assert!(input.raw_state.keyboard.is_held(space));
    assert_eq!(
        input.device_control_value(DeviceId(1), space),
        ActionValue::Bool(true)
    );
    assert_eq!(
        crate::raw_control::resolve_control_value(
            "Keyboard/Space",
            &input.raw_state,
            &input.interner
        ),
        ActionValue::Bool(true)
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

    let mut input = InputResource::new();
    input.add_provider(Box::new(provider));
    input.poll_tick(1.0 / 60.0).expect("raw poll never rejects");

    assert_eq!(input.raw_state.keyboard.text_this_frame(), "你");
    assert_eq!(input.raw_state.keyboard.text_events_this_frame().len(), 3);
    assert!(input.raw_state.keyboard.composition().preedit.is_empty());
    assert!(input.raw_state.keyboard.composition().enabled);
}

#[test]
fn a_press_reads_down_for_exactly_one_frame_then_stays_held() {
    let mut input = InputResource::new();
    input.add_provider(Box::new(ScriptedProvider::new(vec![
        vec![key_event("Keyboard/ArrowLeft", true)],
        Vec::new(),
    ])));

    input.poll_tick(1.0 / 60.0).unwrap();
    let left = ControlId(input.interner.intern("Keyboard/ArrowLeft"));
    assert!(input.raw_state.keyboard.is_down(left));

    input.poll_tick(1.0 / 60.0).unwrap();
    assert!(
        !input.raw_state.keyboard.is_down(left),
        "is_down is a one-frame edge"
    );
    assert!(
        input.raw_state.keyboard.is_held(left),
        "the key is still down, so it stays held"
    );
}

#[test]
fn a_release_event_clears_the_held_set() {
    let mut input = InputResource::new();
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
    let mut input = InputResource::new();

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
    let mut input = InputResource::new();
    input.add_provider(Box::new(ScriptedProvider::new(Vec::new())));
    assert_eq!(input.frame, 0);

    input.poll_tick(1.0 / 60.0).unwrap();
    input.poll_tick(1.0 / 60.0).unwrap();

    assert_eq!(input.frame, 2);
    assert!((input.time - 2.0 * (1.0 / 60.0)).abs() < f64::EPSILON);
}

#[test]
fn interning_is_stable_across_calls() {
    let mut input = InputResource::new();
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
    devices.push(DeviceInfo {
        id: DeviceId(2),
        layout: "TouchScreen".into(),
        name: "Test touch".into(),
        platform_user: None,
        controls: Vec::new(),
    });
    let mut provider = MockProvider::with_devices(devices);
    for (path, value) in [
        ("Keyboard/Space", ActionValue::Bool(true)),
        ("Mouse/LeftButton", ActionValue::Bool(true)),
        (
            "TouchScreen/Finger0/Position",
            ActionValue::Vector2([120.0, 240.0]),
        ),
        ("TouchScreen/Finger0/Phase", ActionValue::Axis(1.0)),
    ] {
        provider.enqueue(QueuedInputEvent {
            device_id: match path.split('/').next().unwrap() {
                "Keyboard" => DeviceId(0),
                "Mouse" => DeviceId(1),
                "TouchScreen" => DeviceId(2),
                _ => unreachable!("fixture uses only the declared layouts"),
            },
            control_path: path.to_owned().into(),
            value,
        });
    }
    app.world
        .resource_mut::<InputResource>()
        .add_provider(Box::new(provider));
    app.update();
    let input = app.world.resource::<InputResource>();
    let space = ControlId(input.interner.lookup("Keyboard/Space").unwrap());
    let left = ControlId(input.interner.lookup("Mouse/LeftButton").unwrap());
    assert!(input.raw_state.keyboard.is_down(space));
    assert!(input.raw_state.mouse.is_down(left));
    assert_eq!(input.raw_state.touch.touch_count, 1);
    assert_eq!(input.raw_state.touch.primary_position(), [120.0, 240.0]);
}
