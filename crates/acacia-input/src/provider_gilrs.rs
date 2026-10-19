use std::hash::Hash;
use std::sync::Mutex;

use crate::hash::HashMap;

use crate::control_path::DeviceId;
use crate::provider::{ControlInfo, DeviceInfo, InputProvider, RawInputEvent};
use crate::raw::TextInputEvent;
use crate::types::{ActionValue, ControlBindingKind};

pub struct GilrsProvider {
    // Browser gamepads are created, polled, and dropped on winit's JS thread.
    // Keep access and drop checked if the resource ever crosses threads.
    #[cfg(target_arch = "wasm32")]
    gilrs: Mutex<send_wrapper::SendWrapper<gilrs::Gilrs>>,
    #[cfg(not(target_arch = "wasm32"))]
    gilrs: Mutex<gilrs::Gilrs>,
    pads: Pads<gilrs::GamepadId>,
}

impl GilrsProvider {
    pub fn new() -> Result<Self, Box<gilrs::Error>> {
        let gilrs_instance = gilrs::Gilrs::new().map_err(Box::new)?;
        let mut pads = Pads::new();
        for (gid, gamepad) in gilrs_instance.gamepads() {
            if gamepad.is_connected() {
                pads.connect(gid, gamepad.name().to_string());
            }
        }
        #[cfg(target_arch = "wasm32")]
        let gilrs_instance = send_wrapper::SendWrapper::new(gilrs_instance);

        Ok(Self {
            gilrs: Mutex::new(gilrs_instance),
            pads,
        })
    }
}

impl InputProvider for GilrsProvider {
    fn poll(&mut self, events: &mut Vec<RawInputEvent>, _text_events: &mut Vec<TextInputEvent>) {
        let gilrs = self.gilrs.get_mut().unwrap();
        let mut pad_events = Vec::new();
        while let Some(gilrs::Event { id, event, .. }) = gilrs.next_event() {
            if let Some(event) = pad_event(gilrs, id, event) {
                pad_events.push((id, event));
            }
        }
        self.pads.map_poll(pad_events, events);
    }

    fn devices(&self) -> &[DeviceInfo] {
        &self.pads.devices
    }

    fn set_haptics(&mut self, _device_id: DeviceId, _low: f32, _high: f32, _duration_secs: f32) {
        // gilrs force feedback requires building an effect with gilrs::ff,
        // which needs async scheduling. Left as no-op for initial implementation.
    }

    fn stop_haptics(&mut self, _device_id: DeviceId) {}
}

/// One pad event as the provider maps it.
///
/// [`GilrsProvider::poll`] translates gilrs events into these, reading what a
/// connect needs from gilrs while it can. The mapping runs on them rather than
/// on gilrs events, whose pad ids only gilrs can create.
#[derive(Debug, Clone, PartialEq)]
enum PadEvent {
    Connected { name: String },
    Disconnected,
    Button(gilrs::Button, bool),
    Axis(gilrs::Axis, f32),
}

fn pad_event(
    gilrs: &gilrs::Gilrs,
    id: gilrs::GamepadId,
    event: gilrs::EventType,
) -> Option<PadEvent> {
    match event {
        gilrs::EventType::Connected => Some(PadEvent::Connected {
            name: gilrs.gamepad(id).name().to_string(),
        }),
        gilrs::EventType::Disconnected => Some(PadEvent::Disconnected),
        gilrs::EventType::ButtonPressed(button, _) => Some(PadEvent::Button(button, true)),
        gilrs::EventType::ButtonReleased(button, _) => Some(PadEvent::Button(button, false)),
        gilrs::EventType::AxisChanged(axis, value, _) => Some(PadEvent::Axis(axis, value)),
        _ => None,
    }
}

/// The pads a provider has registered, keyed by the backend's pad id.
struct Pads<K> {
    devices: Vec<DeviceInfo>,
    ids: HashMap<K, DeviceId>,
    next_device_id: u32,
}

impl<K: Copy + Eq + Hash> Pads<K> {
    fn new() -> Self {
        Self {
            devices: Vec::new(),
            ids: HashMap::default(),
            next_device_id: 100,
        }
    }

    fn connect(&mut self, pad: K, name: String) {
        if self.ids.contains_key(&pad) {
            return;
        }
        let device_id = DeviceId(self.next_device_id);
        self.next_device_id += 1;
        self.ids.insert(pad, device_id);
        self.devices.push(DeviceInfo {
            id: device_id,
            device_type: "Gamepad",
            name,
            controls: gamepad_controls(),
        });
    }

    fn disconnect(&mut self, pad: K) {
        if let Some(device_id) = self.ids.remove(&pad) {
            self.devices.retain(|device| device.id != device_id);
        }
    }

    /// Map one poll's pad events into raw input, in the order they came.
    ///
    /// A connect registers its pad before the events after it are mapped, so
    /// the first events of a pad carry its own device id. An event from a pad
    /// that is not registered has no device to carry and maps to nothing.
    fn map_poll(
        &mut self,
        pad_events: impl IntoIterator<Item = (K, PadEvent)>,
        events: &mut Vec<RawInputEvent>,
    ) {
        for (pad, event) in pad_events {
            let (name, value) = match event {
                PadEvent::Connected { name } => {
                    self.connect(pad, name);
                    continue;
                }
                PadEvent::Disconnected => {
                    self.disconnect(pad);
                    continue;
                }
                PadEvent::Button(button, pressed) => {
                    (map_button(button), ActionValue::Bool(pressed))
                }
                PadEvent::Axis(axis, value) => (map_axis(axis), ActionValue::Axis(value)),
            };
            let (Some(&device_id), Some(name)) = (self.ids.get(&pad), name) else {
                continue;
            };
            events.push(RawInputEvent {
                device_id,
                control_path: format!("Gamepad/{name}"),
                value,
            });
        }
    }
}

fn map_button(btn: gilrs::Button) -> Option<&'static str> {
    match btn {
        gilrs::Button::South => Some("South"),
        gilrs::Button::East => Some("East"),
        gilrs::Button::North => Some("North"),
        gilrs::Button::West => Some("West"),
        gilrs::Button::LeftTrigger => Some("LeftBumper"),
        gilrs::Button::RightTrigger => Some("RightBumper"),
        gilrs::Button::LeftTrigger2 | gilrs::Button::RightTrigger2 => None,
        gilrs::Button::Select => Some("Select"),
        gilrs::Button::Start => Some("Start"),
        gilrs::Button::LeftThumb => Some("LeftStickPress"),
        gilrs::Button::RightThumb => Some("RightStickPress"),
        gilrs::Button::DPadUp => Some("DpadUp"),
        gilrs::Button::DPadDown => Some("DpadDown"),
        gilrs::Button::DPadLeft => Some("DpadLeft"),
        gilrs::Button::DPadRight => Some("DpadRight"),
        gilrs::Button::Mode => Some("Guide"),
        _ => None,
    }
}

fn map_axis(axis: gilrs::Axis) -> Option<&'static str> {
    match axis {
        gilrs::Axis::LeftStickX => Some("LeftStickX"),
        gilrs::Axis::LeftStickY => Some("LeftStickY"),
        gilrs::Axis::RightStickX => Some("RightStickX"),
        gilrs::Axis::RightStickY => Some("RightStickY"),
        gilrs::Axis::LeftZ => Some("LeftTrigger"),
        gilrs::Axis::RightZ => Some("RightTrigger"),
        gilrs::Axis::DPadX => Some("DpadX"),
        gilrs::Axis::DPadY => Some("DpadY"),
        _ => None,
    }
}

fn gamepad_controls() -> Vec<ControlInfo> {
    vec![
        ControlInfo::new("South", ControlBindingKind::Button),
        ControlInfo::new("East", ControlBindingKind::Button),
        ControlInfo::new("North", ControlBindingKind::Button),
        ControlInfo::new("West", ControlBindingKind::Button),
        ControlInfo::new("LeftBumper", ControlBindingKind::Button),
        ControlInfo::new("RightBumper", ControlBindingKind::Button),
        ControlInfo::new("Select", ControlBindingKind::Button),
        ControlInfo::new("Start", ControlBindingKind::Button),
        ControlInfo::new("LeftStickPress", ControlBindingKind::Button),
        ControlInfo::new("RightStickPress", ControlBindingKind::Button),
        ControlInfo::new("DpadUp", ControlBindingKind::Button),
        ControlInfo::new("DpadDown", ControlBindingKind::Button),
        ControlInfo::new("DpadLeft", ControlBindingKind::Button),
        ControlInfo::new("DpadRight", ControlBindingKind::Button),
        ControlInfo::new("Guide", ControlBindingKind::Button),
        ControlInfo::new("LeftStickX", ControlBindingKind::Axis),
        ControlInfo::new("LeftStickY", ControlBindingKind::Axis),
        ControlInfo::new("RightStickX", ControlBindingKind::Axis),
        ControlInfo::new("RightStickY", ControlBindingKind::Axis),
        ControlInfo::new("LeftTrigger", ControlBindingKind::Axis),
        ControlInfo::new("RightTrigger", ControlBindingKind::Axis),
        ControlInfo::new("DpadX", ControlBindingKind::Axis),
        ControlInfo::new("DpadY", ControlBindingKind::Axis),
    ]
}

#[cfg(test)]
#[path = "tests/provider_gilrs/mod.rs"]
mod tests;
