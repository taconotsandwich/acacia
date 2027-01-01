use std::borrow::Cow;
use std::hash::Hash;
use std::sync::Mutex;

use crate::hash::HashMap;

use crate::control_path::{ControlId, ControlPathInterner, InputDeviceId};
use crate::provider::{
    ATTITUDE_SENSOR_DEVICE_ID, ControlInfo, FIRST_DYNAMIC_DEVICE_ID, InputDeviceDescription, InputProvider,
    RawInputEvent,
};
use crate::raw::TextInputEvent;
use crate::types::{GamepadModel, GamepadTrigger, InputControlBindingKind, InputTriggerEffect, InputValue};
use acacia_core::Color;

mod haptics;
#[cfg(all(feature = "hid-haptics", any(target_os = "linux", target_os = "windows")))]
mod hid_haptics;
mod outputs;

use outputs::{PadChange, PadOutputBackend};

pub struct GilrsProvider {
    // Browser gamepads are created, polled, and dropped on winit's JS thread.
    // Keep access and drop checked if the resource ever crosses threads.
    #[cfg(target_arch = "wasm32")]
    gilrs: Mutex<send_wrapper::SendWrapper<gilrs::Gilrs>>,
    #[cfg(not(target_arch = "wasm32"))]
    gilrs: Mutex<gilrs::Gilrs>,
    pads: Pads<gilrs::GamepadId>,
    haptics: haptics::PadHaptics<gilrs::ff::Effect>,
}

/// What drives the trigger effects and light bars in this build.
#[cfg(all(feature = "hid-haptics", any(target_os = "linux", target_os = "windows")))]
fn output_backend() -> Option<Box<dyn PadOutputBackend>> {
    Some(Box::new(hid_haptics::HidHaptics::new()))
}

#[cfg(not(all(feature = "hid-haptics", any(target_os = "linux", target_os = "windows"))))]
fn output_backend() -> Option<Box<dyn PadOutputBackend>> {
    None
}

impl GilrsProvider {
    pub fn new() -> Result<Self, Box<gilrs::Error>> {
        Self::build(gilrs::GilrsBuilder::new(), output_backend())
    }

    /// A provider that reads the pads and moves none of their motors, trigger
    /// effects or light bars. gilrs starts no force feedback thread for it;
    /// that thread wakes twenty times a second for as long as the process
    /// lives, whether or not an effect plays.
    pub fn without_haptics() -> Result<Self, Box<gilrs::Error>> {
        Self::build(gilrs::GilrsBuilder::new().with_force_feedback(false), None)
    }

    fn build(
        builder: gilrs::GilrsBuilder,
        output_backend: Option<Box<dyn PadOutputBackend>>,
    ) -> Result<Self, Box<gilrs::Error>> {
        let mut gilrs_instance = builder.build().map_err(Box::new)?;
        let mut pads = Pads::new();
        for (gid, gamepad) in gilrs_instance.gamepads() {
            if gamepad.is_connected() {
                pads.connect(
                    gid,
                    gamepad.name().to_string(),
                    model_from_names(gamepad.name(), gamepad.os_name()),
                    gamepad.vendor_id().zip(gamepad.product_id()),
                );
            }
        }
        let mut haptics = haptics::PadHaptics::new(output_backend);
        haptics.sync(&mut haptics::GilrsMotors(&mut gilrs_instance), &mut pads);
        #[cfg(target_arch = "wasm32")]
        let gilrs_instance = send_wrapper::SendWrapper::new(gilrs_instance);

        Ok(Self {
            gilrs: Mutex::new(gilrs_instance),
            pads,
            haptics,
        })
    }
}

impl InputProvider for GilrsProvider {
    fn poll(
        &mut self,
        events: &mut Vec<RawInputEvent>,
        _text_events: &mut Vec<TextInputEvent>,
        controls: &mut ControlPathInterner,
    ) {
        let gilrs = self.gilrs.get_mut().unwrap();
        let mut pad_events = Vec::new();
        while let Some(gilrs::Event { id, event, .. }) = gilrs.next_event() {
            if let Some(event) = pad_event(gilrs, id, event) {
                pad_events.push((id, event));
            }
        }
        self.pads.map_poll(pad_events, events, controls);
        self.haptics.sync(&mut haptics::GilrsMotors(gilrs), &mut self.pads);
    }

    fn devices(&self) -> &[InputDeviceDescription] {
        &self.pads.devices
    }

    fn gamepad_model(&self, device_id: InputDeviceId) -> GamepadModel {
        self.pads
            .models
            .get(&device_id)
            .copied()
            .unwrap_or(GamepadModel::Generic)
    }

    fn display_name(&self, device_id: InputDeviceId, control: &str) -> Option<Cow<'_, str>> {
        self.pads.label(device_id, control).map(Cow::Borrowed)
    }

    fn set_haptics(&mut self, device_id: InputDeviceId, low: f32, high: f32, duration_secs: f32) {
        let motors = &mut haptics::GilrsMotors(self.gilrs.get_mut().unwrap());
        self.haptics
            .set_motors(motors, &self.pads, device_id, (low, high), duration_secs);
    }

    fn stop_haptics(&mut self, device_id: InputDeviceId) {
        let motors = &mut haptics::GilrsMotors(self.gilrs.get_mut().unwrap());
        self.haptics.stop(motors, device_id);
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

/// One pad event as the provider maps it.
///
/// [`GilrsProvider::poll`] translates gilrs events into these, reading what a
/// connect needs from gilrs while it can. The mapping runs on them rather than
/// on gilrs events, whose pad ids only gilrs can create.
#[derive(Debug, Clone, PartialEq)]
enum PadEvent {
    Connected {
        name: String,
        model: GamepadModel,
        /// The pad's USB vendor and product id, when it reports them.
        ids: Option<(u16, u16)>,
    },
    Disconnected,
    Button(gilrs::Button, bool),
    Axis(gilrs::Axis, f32),
}

fn pad_event(gilrs: &gilrs::Gilrs, id: gilrs::GamepadId, event: gilrs::EventType) -> Option<PadEvent> {
    match event {
        gilrs::EventType::Connected => Some(PadEvent::Connected {
            name: gilrs.gamepad(id).name().to_string(),
            model: model_from_names(gilrs.gamepad(id).name(), gilrs.gamepad(id).os_name()),
            ids: gilrs.gamepad(id).vendor_id().zip(gilrs.gamepad(id).product_id()),
        }),
        gilrs::EventType::Disconnected => Some(PadEvent::Disconnected),
        gilrs::EventType::ButtonChanged(button, value, _) => button_changed(button, value),
        gilrs::EventType::ButtonPressed(button, _) => Some(PadEvent::Button(button, true)),
        gilrs::EventType::ButtonReleased(button, _) => Some(PadEvent::Button(button, false)),
        gilrs::EventType::AxisChanged(axis, value, _) => Some(PadEvent::Axis(axis, value)),
        _ => None,
    }
}

/// The pads a provider has registered, keyed by the backend's pad id.
struct Pads<K> {
    devices: Vec<InputDeviceDescription>,
    ids: HashMap<K, InputDeviceId>,
    models: HashMap<InputDeviceId, GamepadModel>,
    /// The pads that came or went since the provider last took them.
    changes: Vec<PadChange>,
    next_device_id: u32,
}

impl<K: Copy + Eq + Hash> Pads<K> {
    fn new() -> Self {
        const { assert!(FIRST_DYNAMIC_DEVICE_ID > ATTITUDE_SENSOR_DEVICE_ID.0) };
        Self {
            devices: Vec::new(),
            ids: HashMap::default(),
            models: HashMap::default(),
            changes: Vec::new(),
            next_device_id: FIRST_DYNAMIC_DEVICE_ID,
        }
    }

    fn connect(&mut self, pad: K, name: String, model: GamepadModel, ids: Option<(u16, u16)>) {
        if self.ids.contains_key(&pad) {
            return;
        }
        let device_id = InputDeviceId(self.next_device_id);
        self.next_device_id += 1;
        self.ids.insert(pad, device_id);
        self.models.insert(device_id, model);
        self.changes.push(PadChange::Connected { device: device_id, ids });
        self.devices.push(InputDeviceDescription {
            id: device_id,
            layout: "Gamepad".into(),
            name,
            platform_user: None,
            controls: gamepad_controls(),
        });
    }

    /// What the pad prints on the control at `path`, by its model.
    fn label(&self, device_id: InputDeviceId, path: &str) -> Option<&'static str> {
        let model = *self.models.get(&device_id)?;
        pad_label(model, path.strip_prefix("Gamepad/")?)
    }

    fn disconnect(&mut self, pad: K) {
        if let Some(device_id) = self.ids.remove(&pad) {
            self.devices.retain(|device| device.id != device_id);
            self.models.remove(&device_id);
            self.changes.push(PadChange::Disconnected(device_id));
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
        controls: &mut ControlPathInterner,
    ) {
        for (pad, event) in pad_events {
            let (path, value) = match event {
                PadEvent::Connected { name, model, ids } => {
                    self.connect(pad, name, model, ids);
                    continue;
                }
                PadEvent::Disconnected => {
                    self.disconnect(pad);
                    continue;
                }
                PadEvent::Button(button, pressed) => (map_button(button), InputValue::Button(pressed)),
                PadEvent::Axis(axis, value) => (map_axis(axis), InputValue::Axis(value)),
            };
            let (Some(&device_id), Some(path)) = (self.ids.get(&pad), path) else {
                continue;
            };
            events.push(RawInputEvent {
                device_id,
                control: ControlId(controls.intern(path)),
                value,
            });
        }
    }
}

fn model_from_names(name: &str, os_name: &str) -> GamepadModel {
    for name in [name, os_name] {
        let name = name.to_ascii_lowercase();
        if ["xbox", "x-box", "xinput"].iter().any(|part| name.contains(part)) {
            return GamepadModel::Xbox;
        }
        if ["playstation", "dualshock", "dualsense", "sony", "ps3", "ps4", "ps5"]
            .iter()
            .any(|part| name.contains(part))
        {
            return GamepadModel::PlayStation;
        }
        if ["switch", "joy-con", "nintendo"].iter().any(|part| name.contains(part)) {
            return GamepadModel::Switch;
        }
    }
    GamepadModel::Generic
}

fn button_changed(button: gilrs::Button, value: f32) -> Option<PadEvent> {
    let axis = match button {
        gilrs::Button::LeftTrigger2 => gilrs::Axis::LeftZ,
        gilrs::Button::RightTrigger2 => gilrs::Axis::RightZ,
        _ => return None,
    };
    Some(PadEvent::Axis(axis, value))
}

/// The path of the control a gilrs button drives.
fn map_button(btn: gilrs::Button) -> Option<&'static str> {
    match btn {
        gilrs::Button::South => Some("Gamepad/South"),
        gilrs::Button::East => Some("Gamepad/East"),
        gilrs::Button::North => Some("Gamepad/North"),
        gilrs::Button::West => Some("Gamepad/West"),
        gilrs::Button::LeftTrigger => Some("Gamepad/LeftBumper"),
        gilrs::Button::RightTrigger => Some("Gamepad/RightBumper"),
        gilrs::Button::LeftTrigger2 | gilrs::Button::RightTrigger2 => None,
        gilrs::Button::Select => Some("Gamepad/Select"),
        gilrs::Button::Start => Some("Gamepad/Start"),
        gilrs::Button::LeftThumb => Some("Gamepad/LeftStickPress"),
        gilrs::Button::RightThumb => Some("Gamepad/RightStickPress"),
        gilrs::Button::DPadUp => Some("Gamepad/DpadUp"),
        gilrs::Button::DPadDown => Some("Gamepad/DpadDown"),
        gilrs::Button::DPadLeft => Some("Gamepad/DpadLeft"),
        gilrs::Button::DPadRight => Some("Gamepad/DpadRight"),
        gilrs::Button::Mode => Some("Gamepad/Guide"),
        _ => None,
    }
}

/// The path of the control a gilrs axis drives.
fn map_axis(axis: gilrs::Axis) -> Option<&'static str> {
    match axis {
        gilrs::Axis::LeftStickX => Some("Gamepad/LeftStickX"),
        gilrs::Axis::LeftStickY => Some("Gamepad/LeftStickY"),
        gilrs::Axis::RightStickX => Some("Gamepad/RightStickX"),
        gilrs::Axis::RightStickY => Some("Gamepad/RightStickY"),
        gilrs::Axis::LeftZ => Some("Gamepad/LeftTrigger"),
        gilrs::Axis::RightZ => Some("Gamepad/RightTrigger"),
        gilrs::Axis::DPadX => Some("Gamepad/DpadX"),
        gilrs::Axis::DPadY => Some("Gamepad/DpadY"),
        _ => None,
    }
}

/// The label a pad of `model` prints on `control`, where it names the
/// control otherwise than the layout does. gilrs maps buttons by position,
/// so `South` is the bottom face button on every model.
fn pad_label(model: GamepadModel, control: &str) -> Option<&'static str> {
    let labels: &[(&str, &'static str)] = match model {
        GamepadModel::PlayStation => &[
            ("South", "Cross"),
            ("East", "Circle"),
            ("West", "Square"),
            ("North", "Triangle"),
            ("LeftBumper", "L1"),
            ("RightBumper", "R1"),
            ("LeftTrigger", "L2"),
            ("RightTrigger", "R2"),
            ("LeftStickPress", "L3"),
            ("RightStickPress", "R3"),
            ("Start", "Options"),
            ("Guide", "PS"),
        ],
        GamepadModel::Xbox => &[
            ("South", "A"),
            ("East", "B"),
            ("West", "X"),
            ("North", "Y"),
            ("LeftBumper", "LB"),
            ("RightBumper", "RB"),
            ("LeftTrigger", "LT"),
            ("RightTrigger", "RT"),
            ("LeftStickPress", "LS"),
            ("RightStickPress", "RS"),
            ("Select", "View"),
            ("Start", "Menu"),
            ("Guide", "Xbox"),
        ],
        GamepadModel::Switch => &[
            ("South", "B"),
            ("East", "A"),
            ("West", "Y"),
            ("North", "X"),
            ("LeftBumper", "L"),
            ("RightBumper", "R"),
            ("LeftTrigger", "ZL"),
            ("RightTrigger", "ZR"),
            ("Select", "-"),
            ("Start", "+"),
            ("Guide", "Home"),
        ],
        GamepadModel::Generic => &[],
    };
    labels
        .iter()
        .find(|(name, _)| *name == control)
        .map(|(_, label)| *label)
}

fn gamepad_controls() -> Vec<ControlInfo> {
    vec![
        ControlInfo::new("South", InputControlBindingKind::Button),
        ControlInfo::new("East", InputControlBindingKind::Button),
        ControlInfo::new("North", InputControlBindingKind::Button),
        ControlInfo::new("West", InputControlBindingKind::Button),
        ControlInfo::new("LeftBumper", InputControlBindingKind::Button),
        ControlInfo::new("RightBumper", InputControlBindingKind::Button),
        ControlInfo::new("Select", InputControlBindingKind::Button),
        ControlInfo::new("Start", InputControlBindingKind::Button),
        ControlInfo::new("LeftStickPress", InputControlBindingKind::Button),
        ControlInfo::new("RightStickPress", InputControlBindingKind::Button),
        ControlInfo::new("DpadUp", InputControlBindingKind::Button),
        ControlInfo::new("DpadDown", InputControlBindingKind::Button),
        ControlInfo::new("DpadLeft", InputControlBindingKind::Button),
        ControlInfo::new("DpadRight", InputControlBindingKind::Button),
        ControlInfo::new("Guide", InputControlBindingKind::Button),
        ControlInfo::new("LeftStickX", InputControlBindingKind::Axis),
        ControlInfo::new("LeftStickY", InputControlBindingKind::Axis),
        ControlInfo::new("RightStickX", InputControlBindingKind::Axis),
        ControlInfo::new("RightStickY", InputControlBindingKind::Axis),
        ControlInfo::new("LeftTrigger", InputControlBindingKind::Axis),
        ControlInfo::new("RightTrigger", InputControlBindingKind::Axis),
        ControlInfo::new("DpadX", InputControlBindingKind::Axis),
        ControlInfo::new("DpadY", InputControlBindingKind::Axis),
        ControlInfo::new("LeftStick", InputControlBindingKind::Vector2),
        ControlInfo::new("RightStick", InputControlBindingKind::Vector2),
    ]
}

#[cfg(test)]
#[path = "tests/provider_gilrs/mod.rs"]
mod tests;
