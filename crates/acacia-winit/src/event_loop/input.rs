use std::sync::{Arc, Mutex};

use acacia_input::control_path::DeviceId;
use acacia_input::provider::{ControlInfo, DeviceInfo, InputProvider, RawInputEvent};
use acacia_input::raw::touch::MAX_FINGERS;
use acacia_input::types::{ActionValue, ControlBindingKind};
use winit::keyboard::KeyCode;

/// An InputProvider backed by a shared queue that the winit event loop pushes into.
pub struct WinitInputProvider {
    queue: Arc<Mutex<Vec<RawInputEvent>>>,
    devices: Vec<DeviceInfo>,
}

impl WinitInputProvider {
    pub(super) fn new(queue: Arc<Mutex<Vec<RawInputEvent>>>) -> Self {
        let devices = vec![
            DeviceInfo {
                id: DeviceId(0),
                device_type: "Keyboard",
                name: "Keyboard".to_string(),
                controls: keyboard_controls(),
            },
            DeviceInfo {
                id: DeviceId(1),
                device_type: "Mouse",
                name: "Mouse".to_string(),
                controls: vec![
                    ControlInfo::new("LeftButton", ControlBindingKind::Button),
                    ControlInfo::new("RightButton", ControlBindingKind::Button),
                    ControlInfo::new("MiddleButton", ControlBindingKind::Button),
                    ControlInfo::typed(
                        "Position",
                        ControlBindingKind::None,
                        acacia_input::ActionValueType::Vector2,
                    ),
                    ControlInfo::new("ScrollWheel", ControlBindingKind::Vector2),
                ],
            },
        ];
        Self { queue, devices }
    }
}

fn keyboard_controls() -> Vec<ControlInfo> {
    const NAMES: &[&str] = &[
        "Space",
        "Enter",
        "Escape",
        "Tab",
        "Backspace",
        "LeftShift",
        "RightShift",
        "LeftCtrl",
        "RightCtrl",
        "LeftAlt",
        "RightAlt",
        "ArrowUp",
        "ArrowDown",
        "ArrowLeft",
        "ArrowRight",
        "A",
        "B",
        "C",
        "D",
        "E",
        "F",
        "G",
        "H",
        "I",
        "J",
        "K",
        "L",
        "M",
        "N",
        "O",
        "P",
        "Q",
        "R",
        "S",
        "T",
        "U",
        "V",
        "W",
        "X",
        "Y",
        "Z",
        "Alpha0",
        "Alpha1",
        "Alpha2",
        "Alpha3",
        "Alpha4",
        "Alpha5",
        "Alpha6",
        "Alpha7",
        "Alpha8",
        "Alpha9",
        "F1",
        "F2",
        "F3",
        "F4",
        "F5",
        "F6",
        "F7",
        "F8",
        "F9",
        "F10",
        "F11",
        "F12",
    ];

    NAMES
        .iter()
        .map(|&name| ControlInfo::new(name, ControlBindingKind::Button))
        .collect()
}

impl InputProvider for WinitInputProvider {
    fn poll(&mut self, events: &mut Vec<RawInputEvent>) {
        let mut queue = self.queue.lock().expect("input queue lock poisoned");
        events.append(&mut queue);
    }

    fn devices(&self) -> &[DeviceInfo] {
        &self.devices
    }

    fn set_haptics(&mut self, _device_id: DeviceId, _low: f32, _high: f32, _duration_secs: f32) {}
    fn stop_haptics(&mut self, _device_id: DeviceId) {}
}

#[cfg(target_arch = "wasm32")]
pub(super) fn pointer_button_name(button: i16) -> Option<&'static str> {
    match button {
        0 => Some("LeftButton"),
        1 => Some("MiddleButton"),
        2 => Some("RightButton"),
        _ => None,
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) fn dom_key_code_to_control_name(code: &str) -> Option<&'static str> {
    match code {
        "KeyA" => Some("A"),
        "KeyB" => Some("B"),
        "KeyC" => Some("C"),
        "KeyD" => Some("D"),
        "KeyE" => Some("E"),
        "KeyF" => Some("F"),
        "KeyG" => Some("G"),
        "KeyH" => Some("H"),
        "KeyI" => Some("I"),
        "KeyJ" => Some("J"),
        "KeyK" => Some("K"),
        "KeyL" => Some("L"),
        "KeyM" => Some("M"),
        "KeyN" => Some("N"),
        "KeyO" => Some("O"),
        "KeyP" => Some("P"),
        "KeyQ" => Some("Q"),
        "KeyR" => Some("R"),
        "KeyS" => Some("S"),
        "KeyT" => Some("T"),
        "KeyU" => Some("U"),
        "KeyV" => Some("V"),
        "KeyW" => Some("W"),
        "KeyX" => Some("X"),
        "KeyY" => Some("Y"),
        "KeyZ" => Some("Z"),
        "Digit0" => Some("Alpha0"),
        "Digit1" => Some("Alpha1"),
        "Digit2" => Some("Alpha2"),
        "Digit3" => Some("Alpha3"),
        "Digit4" => Some("Alpha4"),
        "Digit5" => Some("Alpha5"),
        "Digit6" => Some("Alpha6"),
        "Digit7" => Some("Alpha7"),
        "Digit8" => Some("Alpha8"),
        "Digit9" => Some("Alpha9"),
        "Space" => Some("Space"),
        "Enter" => Some("Enter"),
        "Escape" => Some("Escape"),
        "Backspace" => Some("Backspace"),
        "Tab" => Some("Tab"),
        "ShiftLeft" => Some("LeftShift"),
        "ShiftRight" => Some("RightShift"),
        "ControlLeft" => Some("LeftCtrl"),
        "ControlRight" => Some("RightCtrl"),
        "AltLeft" => Some("LeftAlt"),
        "AltRight" => Some("RightAlt"),
        "ArrowUp" => Some("ArrowUp"),
        "ArrowDown" => Some("ArrowDown"),
        "ArrowLeft" => Some("ArrowLeft"),
        "ArrowRight" => Some("ArrowRight"),
        "F1" => Some("F1"),
        "F2" => Some("F2"),
        "F3" => Some("F3"),
        "F4" => Some("F4"),
        "F5" => Some("F5"),
        "F6" => Some("F6"),
        "F7" => Some("F7"),
        "F8" => Some("F8"),
        "F9" => Some("F9"),
        "F10" => Some("F10"),
        "F11" => Some("F11"),
        "F12" => Some("F12"),
        "Delete" => Some("Delete"),
        "Home" => Some("Home"),
        "End" => Some("End"),
        "PageUp" => Some("PageUp"),
        "PageDown" => Some("PageDown"),
        "Insert" => Some("Insert"),
        "CapsLock" => Some("CapsLock"),
        "Comma" => Some("Comma"),
        "Period" => Some("Period"),
        "Slash" => Some("Slash"),
        "Semicolon" => Some("Semicolon"),
        "Quote" => Some("Quote"),
        "BracketLeft" => Some("LeftBracket"),
        "BracketRight" => Some("RightBracket"),
        "Backslash" => Some("Backslash"),
        "Minus" => Some("Minus"),
        "Equal" => Some("Equals"),
        "Backquote" => Some("BackQuote"),
        _ => None,
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) fn queue_input(
    input_queue: &Arc<Mutex<Vec<RawInputEvent>>>,
    control_path: String,
    value: ActionValue,
) {
    input_queue
        .lock()
        .expect("input queue lock poisoned")
        .push(RawInputEvent {
            device_id: DeviceId(0),
            control_path,
            value,
        });
}

/// Engine-facing phase of a touch contact. The numeric `phase_code` matches the
/// values the input plugin decodes from `TouchScreen/FingerN/Phase`
/// (1=Began, 2=Moved, 4=Ended, 5=Canceled); Stationary/None are derived
/// engine-side each frame, so the platform never reports them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TouchKind {
    Began,
    Moved,
    Ended,
    Canceled,
}

impl TouchKind {
    pub(super) fn phase_code(self) -> f32 {
        match self {
            TouchKind::Began => 1.0,
            TouchKind::Moved => 2.0,
            TouchKind::Ended => 4.0,
            TouchKind::Canceled => 5.0,
        }
    }

    pub(super) fn is_terminal(self) -> bool {
        matches!(self, TouchKind::Ended | TouchKind::Canceled)
    }
}

/// Translate one platform touch contact into the control-path/value pairs the
/// input plugin consumes for a finger slot. A live contact (Began/Moved/Ended)
/// reports its position, and its pressure when the platform supplies a force; a
/// Canceled contact is already gone, so it reports phase only and the engine
/// retires the finger on the next frame.
const TOUCH_POSITION_PATHS: [&str; MAX_FINGERS] = [
    "TouchScreen/Finger0/Position",
    "TouchScreen/Finger1/Position",
    "TouchScreen/Finger2/Position",
    "TouchScreen/Finger3/Position",
    "TouchScreen/Finger4/Position",
    "TouchScreen/Finger5/Position",
    "TouchScreen/Finger6/Position",
    "TouchScreen/Finger7/Position",
    "TouchScreen/Finger8/Position",
    "TouchScreen/Finger9/Position",
];

const TOUCH_PRESSURE_PATHS: [&str; MAX_FINGERS] = [
    "TouchScreen/Finger0/Pressure",
    "TouchScreen/Finger1/Pressure",
    "TouchScreen/Finger2/Pressure",
    "TouchScreen/Finger3/Pressure",
    "TouchScreen/Finger4/Pressure",
    "TouchScreen/Finger5/Pressure",
    "TouchScreen/Finger6/Pressure",
    "TouchScreen/Finger7/Pressure",
    "TouchScreen/Finger8/Pressure",
    "TouchScreen/Finger9/Pressure",
];

const TOUCH_PHASE_PATHS: [&str; MAX_FINGERS] = [
    "TouchScreen/Finger0/Phase",
    "TouchScreen/Finger1/Phase",
    "TouchScreen/Finger2/Phase",
    "TouchScreen/Finger3/Phase",
    "TouchScreen/Finger4/Phase",
    "TouchScreen/Finger5/Phase",
    "TouchScreen/Finger6/Phase",
    "TouchScreen/Finger7/Phase",
    "TouchScreen/Finger8/Phase",
    "TouchScreen/Finger9/Phase",
];

pub(super) fn emit_touch_control_events(
    slot: usize,
    kind: TouchKind,
    position: [f32; 2],
    pressure: Option<f32>,
    mut emit: impl FnMut(&'static str, ActionValue),
) {
    if kind != TouchKind::Canceled {
        emit(TOUCH_POSITION_PATHS[slot], ActionValue::Vector2(position));
        if let Some(pressure) = pressure {
            emit(TOUCH_PRESSURE_PATHS[slot], ActionValue::Axis(pressure));
        }
    }
    emit(
        TOUCH_PHASE_PATHS[slot],
        ActionValue::Axis(kind.phase_code()),
    );
}

/// Resolve the finger slot for a platform contact `id`, keeping the assignment
/// stable for the contact's lifetime. A new contact (`can_allocate`) claims the
/// lowest free slot; an existing contact returns its prior slot; a move or
/// release for a contact we never tracked — or a full slot table — yields
/// `None` and is dropped.
pub(super) fn allocate_touch_slot<T: PartialEq + Copy>(
    slots: &mut [Option<T>],
    id: T,
    can_allocate: bool,
) -> Option<usize> {
    if let Some(slot) = slots.iter().position(|s| *s == Some(id)) {
        return Some(slot);
    }
    if can_allocate {
        if let Some(slot) = slots.iter().position(|s| s.is_none()) {
            slots[slot] = Some(id);
            return Some(slot);
        }
    }
    None
}

pub(super) fn is_text_input(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|ch| !ch.is_control())
}

pub(super) fn keycode_to_control_name(key: KeyCode) -> &'static str {
    match key {
        KeyCode::KeyA => "A",
        KeyCode::KeyB => "B",
        KeyCode::KeyC => "C",
        KeyCode::KeyD => "D",
        KeyCode::KeyE => "E",
        KeyCode::KeyF => "F",
        KeyCode::KeyG => "G",
        KeyCode::KeyH => "H",
        KeyCode::KeyI => "I",
        KeyCode::KeyJ => "J",
        KeyCode::KeyK => "K",
        KeyCode::KeyL => "L",
        KeyCode::KeyM => "M",
        KeyCode::KeyN => "N",
        KeyCode::KeyO => "O",
        KeyCode::KeyP => "P",
        KeyCode::KeyQ => "Q",
        KeyCode::KeyR => "R",
        KeyCode::KeyS => "S",
        KeyCode::KeyT => "T",
        KeyCode::KeyU => "U",
        KeyCode::KeyV => "V",
        KeyCode::KeyW => "W",
        KeyCode::KeyX => "X",
        KeyCode::KeyY => "Y",
        KeyCode::KeyZ => "Z",
        KeyCode::Digit0 => "Alpha0",
        KeyCode::Digit1 => "Alpha1",
        KeyCode::Digit2 => "Alpha2",
        KeyCode::Digit3 => "Alpha3",
        KeyCode::Digit4 => "Alpha4",
        KeyCode::Digit5 => "Alpha5",
        KeyCode::Digit6 => "Alpha6",
        KeyCode::Digit7 => "Alpha7",
        KeyCode::Digit8 => "Alpha8",
        KeyCode::Digit9 => "Alpha9",
        KeyCode::Space => "Space",
        KeyCode::Enter => "Enter",
        KeyCode::Escape => "Escape",
        KeyCode::Backspace => "Backspace",
        KeyCode::Tab => "Tab",
        KeyCode::ShiftLeft => "LeftShift",
        KeyCode::ShiftRight => "RightShift",
        KeyCode::ControlLeft => "LeftCtrl",
        KeyCode::ControlRight => "RightCtrl",
        KeyCode::AltLeft => "LeftAlt",
        KeyCode::AltRight => "RightAlt",
        KeyCode::ArrowUp => "ArrowUp",
        KeyCode::ArrowDown => "ArrowDown",
        KeyCode::ArrowLeft => "ArrowLeft",
        KeyCode::ArrowRight => "ArrowRight",
        KeyCode::F1 => "F1",
        KeyCode::F2 => "F2",
        KeyCode::F3 => "F3",
        KeyCode::F4 => "F4",
        KeyCode::F5 => "F5",
        KeyCode::F6 => "F6",
        KeyCode::F7 => "F7",
        KeyCode::F8 => "F8",
        KeyCode::F9 => "F9",
        KeyCode::F10 => "F10",
        KeyCode::F11 => "F11",
        KeyCode::F12 => "F12",
        KeyCode::Delete => "Delete",
        KeyCode::Home => "Home",
        KeyCode::End => "End",
        KeyCode::PageUp => "PageUp",
        KeyCode::PageDown => "PageDown",
        KeyCode::Insert => "Insert",
        KeyCode::CapsLock => "CapsLock",
        KeyCode::Comma => "Comma",
        KeyCode::Period => "Period",
        KeyCode::Slash => "Slash",
        KeyCode::Semicolon => "Semicolon",
        KeyCode::Quote => "Quote",
        KeyCode::BracketLeft => "LeftBracket",
        KeyCode::BracketRight => "RightBracket",
        KeyCode::Backslash => "Backslash",
        KeyCode::Minus => "Minus",
        KeyCode::Equal => "Equals",
        KeyCode::Backquote => "BackQuote",
        _ => "Unknown",
    }
}
