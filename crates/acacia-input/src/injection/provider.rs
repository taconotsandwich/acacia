use std::sync::{Arc, Mutex};

use crate::{
    provider::{ControlInfo, DeviceInfo, InputProvider},
    raw::TextInputEvent,
    ActionValue, ControlBindingKind, DeviceId, InputResource, RawInputEvent,
};

use super::pending::{PendingInput, PendingInputEvent};

#[derive(Default)]
struct QueuedFrame {
    events: Vec<RawInputEvent>,
    text: Vec<TextInputEvent>,
    devices: Vec<DeviceInfo>,
}

#[derive(Clone, Default)]
pub struct InputQueue(Arc<Mutex<QueuedFrame>>);

impl acacia_ecs::Resource for InputQueue {}

impl InputQueue {
    pub fn install(input: &mut InputResource) -> Self {
        let queue = Self::default();
        input.add_provider(Box::new(QueuedInputProvider {
            queue: queue.clone(),
            devices: Vec::new(),
        }));
        queue
    }

    pub fn queue(&self, pending: &PendingInput, previous_pointer: [f32; 2]) {
        let mut frame = self.0.lock().unwrap_or_else(|error| error.into_inner());
        frame.events.clear();
        frame.text.clear();
        frame.devices = vec![device(u32::MAX, "Keyboard"), device(u32::MAX - 1, "Mouse")];
        let mut pointer = None;
        for event in pending.events() {
            let (device, path, value) = match event {
                PendingInputEvent::Key { name, pressed } => (
                    u32::MAX,
                    format!("Keyboard/{name}"),
                    ActionValue::Bool(*pressed),
                ),
                PendingInputEvent::Text(text) => {
                    frame.text.push(TextInputEvent::Commit(text.clone()));
                    continue;
                }
                PendingInputEvent::Pointer(position) => {
                    pointer = Some(*position);
                    (
                        u32::MAX - 1,
                        "Mouse/Position".to_owned(),
                        ActionValue::Vector2(*position),
                    )
                }
                PendingInputEvent::MouseButton { name, pressed } => (
                    u32::MAX - 1,
                    format!("Mouse/{name}"),
                    ActionValue::Bool(*pressed),
                ),
            };
            frame.events.push(RawInputEvent {
                device_id: DeviceId(device),
                control_path: path,
                value,
            });
        }
        if let Some(position) = pointer {
            frame.events.push(RawInputEvent {
                device_id: DeviceId(u32::MAX - 1),
                control_path: "Mouse/Delta".to_owned(),
                value: ActionValue::Vector2([
                    position[0] - previous_pointer[0],
                    position[1] - previous_pointer[1],
                ]),
            });
        }
    }
}

fn device(id: u32, kind: &'static str) -> DeviceInfo {
    use super::controls::KEYS;
    let mut controls = match kind {
        "Keyboard" => KEYS
            .iter()
            .map(|name| ControlInfo::new(name, ControlBindingKind::Button))
            .collect(),
        _ => [
            "LeftButton",
            "RightButton",
            "MiddleButton",
            "Button4",
            "Button5",
        ]
        .iter()
        .map(|name| ControlInfo::new(name, ControlBindingKind::Button))
        .collect::<Vec<_>>(),
    };
    if kind == "Mouse" {
        controls.extend(
            ["Position", "Delta", "ScrollDelta"]
                .iter()
                .map(|name| ControlInfo::new(name, ControlBindingKind::Vector2)),
        );
    }
    DeviceInfo {
        id: DeviceId(id),
        device_type: kind,
        name: format!("Play {kind} {id}"),
        controls,
    }
}

struct QueuedInputProvider {
    queue: InputQueue,
    devices: Vec<DeviceInfo>,
}

impl InputProvider for QueuedInputProvider {
    fn poll(&mut self, events: &mut Vec<RawInputEvent>, text: &mut Vec<TextInputEvent>) {
        let mut frame = self
            .queue
            .0
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        events.append(&mut frame.events);
        text.append(&mut frame.text);
        self.devices.clone_from(&frame.devices);
    }

    fn devices(&self) -> &[DeviceInfo] {
        &self.devices
    }

    fn set_haptics(&mut self, _device: DeviceId, _low: f32, _high: f32, _duration: f32) {}
    fn stop_haptics(&mut self, _device: DeviceId) {}
}
