//! Instruction counts for one input frame of an app that runs `InputPlugin`:
//! the poll of the devices, the raw state, and every action of the active map
//! for every local player.
//!
//! The devices are a full keyboard, a mouse and two pads that report what a
//! case queued, as a platform backend does. The map has 100 actions on
//! buttons, key pairs, key directions, sticks and modified keys, each bound
//! for both control schemes where its kind allows it.

use acacia_core::Vector2;
use std::hint::black_box;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use acacia_app::App;
use acacia_benchmark_support::{Instructions, criterion_parameterized_cases};
use acacia_input::engine::{InputState, control_scheme_new};
use acacia_input::mapping::{ActionDef, ActionMap, Binding, BindingSource, CompositeBinding};
use acacia_input::provider::{ControlInfo, InputDeviceDescription, InputProvider, QueuedInputEvent, RawInputEvent};
use acacia_input::raw::{KEY_NAMES, KEY_PATHS, TextInputEvent};
use acacia_input::types::{InputControlBindingKind, InputValue, InputValueKind};
use acacia_input::{ActionId, ActionType, ControlPathInterner, Input, InputDeviceId, InputPlugin, InputUser};
use criterion::measurement::Measurement;
use criterion::{Criterion, criterion_main};

const KEYBOARD: InputDeviceId = InputDeviceId(0);
const MOUSE: InputDeviceId = InputDeviceId(1);
const PADS: [InputDeviceId; 2] = [InputDeviceId(2), InputDeviceId(3)];

const PAD_BUTTONS: [&str; 14] = [
    "South",
    "East",
    "West",
    "North",
    "LeftBumper",
    "RightBumper",
    "Select",
    "Start",
    "LeftStickPress",
    "RightStickPress",
    "DpadUp",
    "DpadDown",
    "DpadLeft",
    "DpadRight",
];
const PAD_AXES: [&str; 6] = [
    "LeftStickX",
    "LeftStickY",
    "RightStickX",
    "RightStickY",
    "LeftTrigger",
    "RightTrigger",
];

const KEYBOARD_SCHEME: &str = "KeyboardMouse";
const PAD_SCHEME: &str = "Gamepad";

type Queue = Arc<Mutex<Vec<QueuedInputEvent>>>;

struct Devices {
    devices: Vec<InputDeviceDescription>,
    queue: Queue,
}

impl Devices {
    fn new(queue: Queue) -> Self {
        let device = |id, layout: &'static str, controls| InputDeviceDescription {
            id,
            layout: layout.into(),
            name: layout.to_owned(),
            platform_user: None,
            controls,
        };
        let button = |name: &&'static str| ControlInfo::new(*name, InputControlBindingKind::Button);
        let pad = || {
            let axes = PAD_AXES.map(|name| ControlInfo::new(name, InputControlBindingKind::Axis));
            PAD_BUTTONS.iter().map(button).chain(axes).collect()
        };
        Self {
            devices: vec![
                device(KEYBOARD, "Keyboard", KEY_NAMES.iter().map(button).collect()),
                device(
                    MOUSE,
                    "Mouse",
                    vec![
                        ControlInfo::new("LeftButton", InputControlBindingKind::Button),
                        ControlInfo::new("RightButton", InputControlBindingKind::Button),
                        ControlInfo::new("MiddleButton", InputControlBindingKind::Button),
                        ControlInfo::typed("Position", InputControlBindingKind::None, InputValueKind::Vector2),
                        ControlInfo::new("Delta", InputControlBindingKind::Vector2),
                        ControlInfo::new("ScrollDelta", InputControlBindingKind::Vector2),
                    ],
                ),
                device(PADS[0], "Gamepad", pad()),
                device(PADS[1], "Gamepad", pad()),
            ],
            queue,
        }
    }
}

impl InputProvider for Devices {
    fn poll(
        &mut self,
        events: &mut Vec<RawInputEvent>,
        _text: &mut Vec<TextInputEvent>,
        controls: &mut ControlPathInterner,
    ) {
        let mut queue = self.queue.lock().expect("no poll panicked");
        events.extend(queue.drain(..).map(|event| event.intern(controls)));
    }

    fn devices(&self) -> &[InputDeviceDescription] {
        &self.devices
    }

    fn set_haptics(&mut self, _device: InputDeviceId, _low: f32, _high: f32, _duration: f32) {}

    fn stop_haptics(&mut self, _device: InputDeviceId) {}
}

/// The path of the key that the button action `index` is bound to.
fn key(index: usize) -> &'static str {
    KEY_PATHS[index % KEY_PATHS.len()]
}

fn action(index: usize) -> ActionId {
    ActionId::from_key(&format!("action-{index}"))
}

/// A map of `actions` actions: of each ten, seven are buttons, one a key
/// pair, one a direction or stick, and one a key with a modifier.
fn action_map(actions: usize) -> ActionMap {
    let simple = |path: String| BindingSource::Simple { path };
    let mut map = ActionMap::new("gameplay");
    map.default = true;
    for index in 0..actions {
        let pad_button = || simple(format!("Gamepad/{}", PAD_BUTTONS[index % PAD_BUTTONS.len()]));
        let (action_type, value_type, keyboard, pad) = match index % 10 {
            7 => (
                ActionType::Axis,
                InputValueKind::Axis,
                BindingSource::Composite(CompositeBinding::TwoKey {
                    negative: key(index).into(),
                    positive: key(index + 1).into(),
                }),
                simple(format!("Gamepad/{}", PAD_AXES[index / 10 % PAD_AXES.len()])),
            ),
            8 => (
                ActionType::Vector2,
                InputValueKind::Vector2,
                BindingSource::Composite(CompositeBinding::Directions {
                    up: key(index).into(),
                    down: key(index + 1).into(),
                    left: key(index + 2).into(),
                    right: key(index + 3).into(),
                }),
                simple("Gamepad/LeftStick".into()),
            ),
            9 => (
                ActionType::Button,
                InputValueKind::Button,
                BindingSource::Composite(CompositeBinding::OneModifier {
                    modifier: "Keyboard/ControlLeft".into(),
                    binding: key(index).into(),
                }),
                pad_button(),
            ),
            _ => (
                ActionType::Button,
                InputValueKind::Button,
                simple(key(index).into()),
                pad_button(),
            ),
        };
        let name = format!("action-{index}");
        let action_id = action(index);
        let binding = |scheme: &str, source| Binding {
            id: None,
            source,
            scheme: scheme.into(),
            processors: Vec::new(),
            interaction: None,
        };
        map.bindings.insert(
            action_id,
            vec![binding(KEYBOARD_SCHEME, keyboard), binding(PAD_SCHEME, pad)],
        );
        map.actions.insert(
            name.clone(),
            ActionDef {
                key: name.clone(),
                name,
                action_type,
                value_type,
                action_id,
            },
        );
    }
    map
}

fn event(device_id: InputDeviceId, control_path: &'static str, value: InputValue) -> QueuedInputEvent {
    QueuedInputEvent {
        device_id,
        control_path: control_path.into(),
        value,
    }
}

/// The button action whose key group `group` of a burst presses.
fn burst_key(group: usize) -> usize {
    group % 7
}

/// `count` events of a hand on the mouse and one on the keys. Of each eight,
/// six are motion, one presses the next key and one releases the key before
/// it, so the last key pressed stays down.
fn burst(count: usize) -> Vec<QueuedInputEvent> {
    (0..count)
        .map(|index| match (index % 8, index / 8) {
            (0, _) => event(
                MOUSE,
                "Mouse/Position",
                InputValue::Vector2(Vector2::new(index as f32, 40.0)),
            ),
            (6, group) if group > 0 => event(KEYBOARD, key(burst_key(group - 1)), InputValue::Button(false)),
            (7, group) => event(KEYBOARD, key(burst_key(group)), InputValue::Button(true)),
            _ => event(MOUSE, "Mouse/Delta", InputValue::Vector2(Vector2::new(1.0, -0.5))),
        })
        .collect()
}

struct Players {
    app: App,
    queue: Queue,
    users: Vec<InputUser>,
}

impl Players {
    /// An app that has run some frames with its devices connected. One player
    /// uses the keyboard and mouse last; of two, the second has a pad.
    fn new(players: usize, actions: usize) -> Self {
        let queue = Queue::default();
        let mut input = InputState::new();
        input.set_provider(Box::new(Devices::new(queue.clone())));
        if actions > 0 {
            let map = action_map(actions);
            assert_eq!(map.actions.len(), actions);
            input.action_maps.maps.insert(map.name.clone(), map);
        }
        for (name, requires, default) in [
            (KEYBOARD_SCHEME, vec!["Keyboard".into(), "Mouse".into()], true),
            (PAD_SCHEME, vec!["Gamepad".into()], false),
        ] {
            input
                .action_maps
                .schemes
                .push(control_scheme_new(name, requires, default));
        }
        let mut app = App::new();
        app.add_resource(input.into_input());
        app.add_plugin(InputPlugin);
        let mut result = Self {
            app,
            queue,
            users: Vec::new(),
        };
        result.settle();
        result.users = {
            let mut resource = result.app.world.resource_mut::<Input>();
            let input = InputState::of_mut(&mut resource);
            let first = input.primary_user();
            let mut users = vec![first];
            if players == 2 {
                let second = input.add_user().expect("a second player joins");
                for (user, device) in [(first, KEYBOARD), (first, MOUSE), (second, PADS[0])] {
                    input.pair(user, device).expect("the device is connected");
                }
                users.push(second);
            }
            users
        };
        result.queue([
            event(PADS[0], "Gamepad/South", InputValue::Button(true)),
            event(PADS[0], "Gamepad/South", InputValue::Button(false)),
            event(KEYBOARD, key(60), InputValue::Button(true)),
            event(KEYBOARD, key(60), InputValue::Button(false)),
        ]);
        result.settle();
        result
    }

    fn queue(&self, events: impl IntoIterator<Item = QueuedInputEvent>) {
        self.queue.lock().expect("no poll panicked").extend(events);
    }

    fn settle(&mut self) {
        for _ in 0..8 {
            self.app.update();
        }
    }

    fn frame_number(&self) -> u64 {
        InputState::of(&self.app.world.resource::<Input>()).frame
    }

    fn pressed(&self, player: usize, index: usize) -> bool {
        let resource = self.app.world.resource::<Input>();
        let user = InputState::of(&resource)
            .user(self.users[player])
            .expect("the player is in the game");
        user.intent_log.is_pressed(action(index))
    }

    fn counted_frame(&mut self) {
        let frame = self.frame_number();
        Instructions.start();
        black_box(&mut self.app).update();
        Instructions.end(());
        assert_eq!(self.frame_number(), frame + 1);
        assert!(self.queue.lock().expect("no poll panicked").is_empty());
    }
}

/// What the players do in the counted frame.
#[derive(Clone, Copy)]
enum Play {
    Nothing,
    /// Two keys and a mouse button held since an earlier frame.
    Holding,
    /// This many mouse and key events.
    Burst(usize),
}

fn frame_cases(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("input/frame");
    criterion_parameterized_cases!(
        group,
        [
            ("input.frame.idle.actions-0", (1, 0, Play::Nothing)),
            ("input.frame.idle.actions-100", (1, 100, Play::Nothing)),
            ("input.frame.held.actions-100", (1, 100, Play::Holding)),
            ("input.frame.burst-8.actions-100", (1, 100, Play::Burst(8))),
            ("input.frame.burst-64.actions-0", (1, 0, Play::Burst(64))),
            ("input.frame.burst-64.actions-100", (1, 100, Play::Burst(64))),
            ("input.frame.idle.actions-100.players-2", (2, 100, Play::Nothing)),
            ("input.frame.burst-8.actions-100.players-2", (2, 100, Play::Burst(8))),
        ],
        |b, &(players, actions, play): &(usize, usize, Play)| {
            b.iter_custom(|iterations| {
                for _ in 0..iterations {
                    let mut game = Players::new(players, actions);
                    match play {
                        Play::Nothing => {}
                        Play::Holding => {
                            game.queue([
                                event(KEYBOARD, key(0), InputValue::Button(true)),
                                event(KEYBOARD, key(1), InputValue::Button(true)),
                                event(MOUSE, "Mouse/LeftButton", InputValue::Button(true)),
                            ]);
                            game.settle();
                        }
                        Play::Burst(events) => game.queue(burst(events)),
                    }
                    game.counted_frame();
                    if actions > 0 {
                        let last_key = match play {
                            Play::Nothing => None,
                            Play::Holding => Some(1),
                            Play::Burst(events) => Some(burst_key(events / 8 - 1)),
                        };
                        for index in 0..7 {
                            let down = last_key == Some(index) || matches!(play, Play::Holding) && index == 0;
                            assert_eq!(game.pressed(0, index), down, "action {index}");
                        }
                    }
                }
                Duration::ZERO
            });
        },
    );
    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, frame_cases);
criterion_main!(benches);
