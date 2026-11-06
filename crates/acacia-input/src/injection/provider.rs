use acacia_input_core::KeyLabels;
use std::sync::{Arc, Mutex};

use crate::{
    ActionValue, ControlBindingKind, ControlPathInterner, DeviceId, InputResource, RawInputEvent,
    provider::{ControlInfo, DeviceInfo, InputProvider, QueuedInputEvent},
    raw::TextInputEvent,
};

use super::pending::{PendingInput, PendingInputEvent};

#[derive(Default)]
struct QueuedFrame {
    key_labels: Option<KeyLabels>,
    events: Vec<QueuedInputEvent>,
    text: Vec<TextInputEvent>,
    devices: Vec<DeviceInfo>,
}

#[derive(Clone, Default)]
pub struct InputQueue(Arc<Mutex<QueuedFrame>>);

impl acacia_ecs::Resource for InputQueue {}

impl InputQueue {
    /// Replace the injected keyboard's display labels at its next poll.
    pub fn set_key_labels(&self, labels: Vec<(String, String)>) {
        self.0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .key_labels = Some(KeyLabels::new(labels));
    }

    pub fn install(input: &mut InputResource) -> Self {
        let queue = Self::default();
        input.add_provider(Box::new(QueuedInputProvider {
            queue: queue.clone(),
            devices: Vec::new(),
            key_labels: KeyLabels::default(),
        }));
        queue
    }

    /// Queue `pending` as the next poll's input. Committed text, and a
    /// composition's start and preedit, are dropped unless
    /// `text_input_claimed`, as a built game's window gets none of them while
    /// the game's text input is off. A composition's end always passes, as a
    /// platform always reports one.
    pub fn queue(
        &self,
        pending: &PendingInput,
        previous_pointer: [f32; 2],
        text_input_claimed: bool,
    ) {
        let mut frame = self.0.lock().unwrap_or_else(|error| error.into_inner());
        frame.events.clear();
        frame.text.clear();
        let previous_gamepads = frame
            .devices
            .iter()
            .filter(|device| device.layout == "Gamepad")
            .map(|device| device.id.0)
            .collect::<Vec<_>>();
        frame.devices = vec![device(u32::MAX, "Keyboard"), device(u32::MAX - 1, "Mouse")];
        frame
            .devices
            .extend(pending.gamepad_ids().map(|id| device(id, "Gamepad")));
        for id in pending
            .gamepad_ids()
            .filter(|id| !previous_gamepads.contains(id))
        {
            frame.events.push(QueuedInputEvent {
                device_id: DeviceId(id),
                control_path: "Gamepad/South".into(),
                value: ActionValue::None,
            });
        }
        let mut pointer = None;
        let mut wheel = [0.0, 0.0];
        let mut motion = None;
        for event in pending.events() {
            let (device, path, value) = match event {
                PendingInputEvent::Key { name, pressed } => (
                    u32::MAX,
                    format!("Keyboard/{name}").into(),
                    ActionValue::Bool(*pressed),
                ),
                PendingInputEvent::Text(text) => {
                    if text_input_claimed {
                        frame.text.push(TextInputEvent::Commit(text.clone()));
                    }
                    continue;
                }
                PendingInputEvent::CompositionStarted => {
                    if text_input_claimed {
                        frame.text.push(TextInputEvent::CompositionEnabled);
                    }
                    continue;
                }
                PendingInputEvent::CompositionUpdated { text, selection } => {
                    if text_input_claimed {
                        frame.text.push(TextInputEvent::Preedit {
                            text: text.clone(),
                            selection: *selection,
                        });
                    }
                    continue;
                }
                PendingInputEvent::CompositionEnded => {
                    frame.text.push(TextInputEvent::CompositionDisabled);
                    continue;
                }
                PendingInputEvent::Pointer(position) => {
                    pointer = Some(*position);
                    (
                        u32::MAX - 1,
                        "Mouse/Position".into(),
                        ActionValue::Vector2(*position),
                    )
                }
                PendingInputEvent::MouseButton { name, pressed } => (
                    u32::MAX - 1,
                    format!("Mouse/{name}").into(),
                    ActionValue::Bool(*pressed),
                ),
                PendingInputEvent::Wheel(delta) => {
                    wheel = [wheel[0] + delta[0], wheel[1] + delta[1]];
                    continue;
                }
                PendingInputEvent::Motion(delta) => {
                    let [x, y] = motion.unwrap_or([0.0, 0.0]);
                    motion = Some([x + delta[0], y + delta[1]]);
                    continue;
                }
                PendingInputEvent::GamepadButton {
                    device,
                    name,
                    pressed,
                } => (
                    *device,
                    format!("Gamepad/{name}").into(),
                    ActionValue::Bool(*pressed),
                ),
                PendingInputEvent::GamepadAxis {
                    device,
                    name,
                    value,
                } => (
                    *device,
                    format!("Gamepad/{name}").into(),
                    ActionValue::Axis(*value),
                ),
            };
            frame.events.push(QueuedInputEvent {
                device_id: DeviceId(device),
                control_path: path,
                value,
            });
        }
        // Raw motion is what a held cursor reports, so a frame that has it
        // moves by it alone; otherwise the pointer's move is the frame's delta.
        let delta = motion.or_else(|| {
            pointer.map(|position| {
                [
                    position[0] - previous_pointer[0],
                    position[1] - previous_pointer[1],
                ]
            })
        });
        if let Some(delta) = delta {
            frame.events.push(QueuedInputEvent {
                device_id: DeviceId(u32::MAX - 1),
                control_path: "Mouse/Delta".into(),
                value: ActionValue::Vector2(delta),
            });
        }
        if wheel != [0.0, 0.0] {
            frame.events.push(QueuedInputEvent {
                device_id: DeviceId(u32::MAX - 1),
                control_path: "Mouse/ScrollDelta".into(),
                value: ActionValue::Vector2(wheel),
            });
        }
    }
}

fn device(id: u32, kind: &'static str) -> DeviceInfo {
    use super::controls::{GAMEPAD_AXES, GAMEPAD_BUTTONS};
    let mut controls = match kind {
        "Keyboard" => crate::raw::KEY_NAMES
            .iter()
            .map(|name| ControlInfo::new(*name, ControlBindingKind::Button))
            .collect(),
        "Gamepad" => GAMEPAD_BUTTONS
            .iter()
            .map(|name| ControlInfo::new(*name, ControlBindingKind::Button))
            .collect(),
        _ => [
            "LeftButton",
            "RightButton",
            "MiddleButton",
            "Button4",
            "Button5",
        ]
        .iter()
        .map(|name| ControlInfo::new(*name, ControlBindingKind::Button))
        .collect::<Vec<_>>(),
    };
    if kind == "Gamepad" {
        controls.extend(
            GAMEPAD_AXES
                .iter()
                .map(|name| ControlInfo::new(*name, ControlBindingKind::Axis)),
        );
    } else if kind == "Mouse" {
        controls.extend(
            ["Position", "Delta", "ScrollDelta"]
                .iter()
                .map(|name| ControlInfo::new(*name, ControlBindingKind::Vector2)),
        );
    }
    DeviceInfo {
        id: DeviceId(id),
        layout: kind.into(),
        name: format!("Play {kind} {id}"),
        platform_user: None,
        controls,
    }
}

struct QueuedInputProvider {
    key_labels: KeyLabels,
    queue: InputQueue,
    devices: Vec<DeviceInfo>,
}

impl InputProvider for QueuedInputProvider {
    fn poll(
        &mut self,
        events: &mut Vec<RawInputEvent>,
        text: &mut Vec<TextInputEvent>,
        controls: &mut ControlPathInterner,
    ) {
        let mut frame = self
            .queue
            .0
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        events.extend(frame.events.drain(..).map(|event| event.intern(controls)));
        text.append(&mut frame.text);
        self.devices.clone_from(&frame.devices);
        if let Some(labels) = frame.key_labels.take() {
            self.key_labels = labels;
        }
    }

    fn devices(&self) -> &[DeviceInfo] {
        &self.devices
    }

    fn display_name(&self, device: DeviceId, control: &str) -> Option<std::borrow::Cow<'_, str>> {
        if device != DeviceId(u32::MAX) {
            return None;
        }
        self.key_labels
            .label(control.strip_prefix("Keyboard/")?)
            .map(std::borrow::Cow::Borrowed)
    }

    fn set_haptics(&mut self, _device: DeviceId, _low: f32, _high: f32, _duration: f32) {}
    fn stop_haptics(&mut self, _device: DeviceId) {}
}
