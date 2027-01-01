use acacia_core::Vector2;
use std::borrow::Cow;
use std::sync::{Arc, Mutex};

use acacia_input_core::PointerId;
use acacia_input_core::control_path::{ControlPathInterner, InputDeviceId};
use acacia_input_core::key_labels::KeyLabels;
#[cfg(test)]
use acacia_input_core::provider::PEN_DEVICE_ID;
use acacia_input_core::provider::{
    ControlInfo, InputDeviceDescription, InputProvider, KEYBOARD_DEVICE_ID, MOUSE_DEVICE_ID, QueuedInputEvent,
    RawInputEvent,
};
use acacia_input_core::raw::{KEY_NAMES, TextInputEvent, touch::MAX_FINGERS};
use acacia_input_core::types::{InputControlBindingKind, InputValue, MotionSensorPermission};
use acacia_window::{PointerButton, PointerKind, WindowEventKind, WindowWheelPhase, WindowWheelUnit};
use winit::event::{MouseScrollDelta, TouchPhase};
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};

use super::pen_and_sensors::is_motion_sensor_device;
#[cfg(any(test, target_arch = "wasm32", target_os = "windows", target_os = "ios"))]
use super::pen_and_sensors::pen::PenSample;

/// Every key winit reports, at the position of its name in [`KEY_NAMES`].
pub(super) const KEY_CODES: [KeyCode; KEY_NAMES.len()] = [
    KeyCode::Backquote,
    KeyCode::Backslash,
    KeyCode::BracketLeft,
    KeyCode::BracketRight,
    KeyCode::Comma,
    KeyCode::Digit0,
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
    KeyCode::Equal,
    KeyCode::IntlBackslash,
    KeyCode::IntlRo,
    KeyCode::IntlYen,
    KeyCode::KeyA,
    KeyCode::KeyB,
    KeyCode::KeyC,
    KeyCode::KeyD,
    KeyCode::KeyE,
    KeyCode::KeyF,
    KeyCode::KeyG,
    KeyCode::KeyH,
    KeyCode::KeyI,
    KeyCode::KeyJ,
    KeyCode::KeyK,
    KeyCode::KeyL,
    KeyCode::KeyM,
    KeyCode::KeyN,
    KeyCode::KeyO,
    KeyCode::KeyP,
    KeyCode::KeyQ,
    KeyCode::KeyR,
    KeyCode::KeyS,
    KeyCode::KeyT,
    KeyCode::KeyU,
    KeyCode::KeyV,
    KeyCode::KeyW,
    KeyCode::KeyX,
    KeyCode::KeyY,
    KeyCode::KeyZ,
    KeyCode::Minus,
    KeyCode::Period,
    KeyCode::Quote,
    KeyCode::Semicolon,
    KeyCode::Slash,
    KeyCode::AltLeft,
    KeyCode::AltRight,
    KeyCode::Backspace,
    KeyCode::CapsLock,
    KeyCode::ContextMenu,
    KeyCode::ControlLeft,
    KeyCode::ControlRight,
    KeyCode::Enter,
    KeyCode::SuperLeft,
    KeyCode::SuperRight,
    KeyCode::ShiftLeft,
    KeyCode::ShiftRight,
    KeyCode::Space,
    KeyCode::Tab,
    KeyCode::Convert,
    KeyCode::KanaMode,
    KeyCode::Lang1,
    KeyCode::Lang2,
    KeyCode::Lang3,
    KeyCode::Lang4,
    KeyCode::Lang5,
    KeyCode::NonConvert,
    KeyCode::Delete,
    KeyCode::End,
    KeyCode::Help,
    KeyCode::Home,
    KeyCode::Insert,
    KeyCode::PageDown,
    KeyCode::PageUp,
    KeyCode::ArrowDown,
    KeyCode::ArrowLeft,
    KeyCode::ArrowRight,
    KeyCode::ArrowUp,
    KeyCode::NumLock,
    KeyCode::Numpad0,
    KeyCode::Numpad1,
    KeyCode::Numpad2,
    KeyCode::Numpad3,
    KeyCode::Numpad4,
    KeyCode::Numpad5,
    KeyCode::Numpad6,
    KeyCode::Numpad7,
    KeyCode::Numpad8,
    KeyCode::Numpad9,
    KeyCode::NumpadAdd,
    KeyCode::NumpadBackspace,
    KeyCode::NumpadClear,
    KeyCode::NumpadClearEntry,
    KeyCode::NumpadComma,
    KeyCode::NumpadDecimal,
    KeyCode::NumpadDivide,
    KeyCode::NumpadEnter,
    KeyCode::NumpadEqual,
    KeyCode::NumpadHash,
    KeyCode::NumpadMemoryAdd,
    KeyCode::NumpadMemoryClear,
    KeyCode::NumpadMemoryRecall,
    KeyCode::NumpadMemoryStore,
    KeyCode::NumpadMemorySubtract,
    KeyCode::NumpadMultiply,
    KeyCode::NumpadParenLeft,
    KeyCode::NumpadParenRight,
    KeyCode::NumpadStar,
    KeyCode::NumpadSubtract,
    KeyCode::Escape,
    KeyCode::Fn,
    KeyCode::FnLock,
    KeyCode::PrintScreen,
    KeyCode::ScrollLock,
    KeyCode::Pause,
    KeyCode::BrowserBack,
    KeyCode::BrowserFavorites,
    KeyCode::BrowserForward,
    KeyCode::BrowserHome,
    KeyCode::BrowserRefresh,
    KeyCode::BrowserSearch,
    KeyCode::BrowserStop,
    KeyCode::Eject,
    KeyCode::LaunchApp1,
    KeyCode::LaunchApp2,
    KeyCode::LaunchMail,
    KeyCode::MediaPlayPause,
    KeyCode::MediaSelect,
    KeyCode::MediaStop,
    KeyCode::MediaTrackNext,
    KeyCode::MediaTrackPrevious,
    KeyCode::Power,
    KeyCode::Sleep,
    KeyCode::AudioVolumeDown,
    KeyCode::AudioVolumeMute,
    KeyCode::AudioVolumeUp,
    KeyCode::WakeUp,
    KeyCode::Meta,
    KeyCode::Hyper,
    KeyCode::Turbo,
    KeyCode::Abort,
    KeyCode::Resume,
    KeyCode::Suspend,
    KeyCode::Again,
    KeyCode::Copy,
    KeyCode::Cut,
    KeyCode::Find,
    KeyCode::Open,
    KeyCode::Paste,
    KeyCode::Props,
    KeyCode::Select,
    KeyCode::Undo,
    KeyCode::Hiragana,
    KeyCode::Katakana,
    KeyCode::F1,
    KeyCode::F2,
    KeyCode::F3,
    KeyCode::F4,
    KeyCode::F5,
    KeyCode::F6,
    KeyCode::F7,
    KeyCode::F8,
    KeyCode::F9,
    KeyCode::F10,
    KeyCode::F11,
    KeyCode::F12,
    KeyCode::F13,
    KeyCode::F14,
    KeyCode::F15,
    KeyCode::F16,
    KeyCode::F17,
    KeyCode::F18,
    KeyCode::F19,
    KeyCode::F20,
    KeyCode::F21,
    KeyCode::F22,
    KeyCode::F23,
    KeyCode::F24,
    KeyCode::F25,
    KeyCode::F26,
    KeyCode::F27,
    KeyCode::F28,
    KeyCode::F29,
    KeyCode::F30,
    KeyCode::F31,
    KeyCode::F32,
    KeyCode::F33,
    KeyCode::F34,
    KeyCode::F35,
];

/// An InputProvider backed by a shared queue that the winit event loop pushes into.
pub struct WinitInputProvider {
    queue: SharedInputQueue,
    devices: Vec<InputDeviceDescription>,
    key_labels: KeyLabels,
}

#[derive(Default)]
pub(super) struct WinitInputQueue {
    control_events: Vec<QueuedInputEvent>,
    text_events: Vec<TextInputEvent>,
    /// Labels the platform backend read from a new keyboard layout, for
    /// the provider's next poll.
    key_labels: Option<KeyLabels>,
    /// Dynamically registered platform devices (pen, motion sensors) beyond
    /// the always-present Keyboard (0) and Mouse (1).
    extra_devices: Vec<InputDeviceDescription>,
    /// Last emitted pen reading, so subsequent pen updates only queue controls
    /// whose values changed.
    #[cfg(any(test, target_arch = "wasm32", target_os = "windows", target_os = "ios"))]
    last_pen_sample: Option<PenSample>,
    /// Optional platform motion sensor controller (Web, Android, iOS).
    motion_sensors: Option<Box<dyn super::pen_and_sensors::MotionSensorBackend>>,
}

pub(super) type SharedInputQueue = Arc<Mutex<WinitInputQueue>>;

impl WinitInputQueue {
    pub(super) fn push_control(&mut self, event: QueuedInputEvent) {
        self.control_events.push(event);
    }

    pub(super) fn push_text(&mut self, event: TextInputEvent) {
        self.text_events.push(event);
    }

    #[cfg(any(test, target_arch = "wasm32", target_os = "windows", target_os = "ios"))]
    pub(super) fn ensure_device(&mut self, id: InputDeviceId, build: impl FnOnce() -> InputDeviceDescription) {
        if !self.extra_devices.iter().any(|device| device.id == id) {
            self.extra_devices.push(build());
        }
    }

    #[cfg(any(test, target_arch = "wasm32", target_os = "windows", target_os = "ios"))]
    pub(super) fn push_pen_sample(&mut self, sample: PenSample) {
        let mut last = self.last_pen_sample;
        sample.emit_changes(&mut last, |event| self.control_events.push(event));
        self.last_pen_sample = last;
    }

    #[cfg(test)]
    pub(super) fn remove_device(&mut self, id: InputDeviceId) {
        self.extra_devices.retain(|device| device.id != id);
        if id == PEN_DEVICE_ID {
            self.last_pen_sample = None;
        }
    }

    pub(super) fn drop_motion_sensor_devices_and_events(&mut self) {
        self.extra_devices.retain(|device| !is_motion_sensor_device(device.id));
        self.control_events
            .retain(|event| !is_motion_sensor_device(event.device_id));
    }

    #[cfg(any(test, target_arch = "wasm32", target_os = "android", target_os = "ios"))]
    pub(super) fn install_motion_sensors(&mut self, backend: Box<dyn super::pen_and_sensors::MotionSensorBackend>) {
        self.motion_sensors = Some(backend);
    }

    #[cfg(any(test, target_os = "android", target_os = "ios"))]
    pub(super) fn set_motion_sensors_paused(&mut self, paused: bool) {
        if let Some(backend) = self.motion_sensors.as_mut() {
            backend.set_paused(paused);
        }
    }

    #[cfg(any(
        test,
        target_os = "macos",
        all(target_os = "linux", any(feature = "x11", feature = "wayland"))
    ))]
    pub(super) fn install_key_labels(&mut self, labels: KeyLabels) {
        self.key_labels = Some(labels);
    }

    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.control_events.is_empty() && self.text_events.is_empty()
    }

    fn drain_into(
        &mut self,
        control_events: &mut Vec<RawInputEvent>,
        text_events: &mut Vec<TextInputEvent>,
        controls: &mut ControlPathInterner,
    ) {
        control_events.extend(self.control_events.drain(..).map(|event| event.intern(controls)));
        text_events.append(&mut self.text_events);
    }
}

impl WinitInputProvider {
    pub(super) fn new(queue: SharedInputQueue) -> Self {
        let devices = vec![
            InputDeviceDescription {
                id: KEYBOARD_DEVICE_ID,
                layout: "Keyboard".into(),
                name: "Keyboard".to_string(),
                platform_user: None,
                controls: keyboard_controls(),
            },
            InputDeviceDescription {
                id: MOUSE_DEVICE_ID,
                layout: "Mouse".into(),
                name: "Mouse".to_string(),
                platform_user: None,
                controls: vec![
                    ControlInfo::new("LeftButton", InputControlBindingKind::Button),
                    ControlInfo::new("RightButton", InputControlBindingKind::Button),
                    ControlInfo::new("MiddleButton", InputControlBindingKind::Button),
                    ControlInfo::new("Button4", InputControlBindingKind::Button),
                    ControlInfo::new("Button5", InputControlBindingKind::Button),
                    ControlInfo::typed(
                        "Position",
                        InputControlBindingKind::None,
                        acacia_input_core::InputValueKind::Vector2,
                    ),
                    ControlInfo::new("Delta", InputControlBindingKind::Vector2),
                    ControlInfo::new("ScrollDelta", InputControlBindingKind::Vector2),
                ],
            },
        ];
        Self {
            queue,
            devices,
            key_labels: KeyLabels::default(),
        }
    }
}

fn sync_extra_devices(devices: &mut Vec<InputDeviceDescription>, extra: &[InputDeviceDescription]) {
    const BASE_DEVICE_COUNT: usize = 2;
    if devices.len() == BASE_DEVICE_COUNT + extra.len()
        && devices[BASE_DEVICE_COUNT..]
            .iter()
            .zip(extra)
            .all(|(left, right)| left.id == right.id && left.layout == right.layout)
    {
        return;
    }
    devices.truncate(BASE_DEVICE_COUNT);
    devices.extend(extra.iter().cloned());
}

fn keyboard_controls() -> Vec<ControlInfo> {
    KEY_NAMES
        .iter()
        .map(|name| ControlInfo::new(*name, InputControlBindingKind::Button))
        .collect()
}

impl InputProvider for WinitInputProvider {
    fn poll(
        &mut self,
        events: &mut Vec<RawInputEvent>,
        text_events: &mut Vec<TextInputEvent>,
        controls: &mut ControlPathInterner,
    ) {
        let mut queue = self.queue.lock().expect("input queue lock poisoned");
        let queue = &mut *queue;
        if let Some(backend) = queue.motion_sensors.as_mut() {
            backend.poll(&mut queue.control_events, &mut queue.extra_devices);
        }
        if let Some(labels) = queue.key_labels.take() {
            self.key_labels = labels;
        }
        sync_extra_devices(&mut self.devices, &queue.extra_devices);
        queue.drain_into(events, text_events, controls);
    }

    fn devices(&self) -> &[InputDeviceDescription] {
        &self.devices
    }

    /// A key's label under the keyboard layout in use.
    fn display_name(&self, _device_id: InputDeviceId, control: &str) -> Option<Cow<'_, str>> {
        let key = control.strip_prefix("Keyboard/")?;
        self.key_labels.label(key).map(Cow::Borrowed)
    }

    fn set_haptics(&mut self, _device_id: InputDeviceId, _low: f32, _high: f32, _duration_secs: f32) {}
    fn stop_haptics(&mut self, _device_id: InputDeviceId) {}

    fn set_motion_sensors_enabled(&mut self, enabled: bool) {
        let mut queue = self.queue.lock().expect("input queue lock poisoned");
        let queue = &mut *queue;
        if let Some(backend) = queue.motion_sensors.as_mut() {
            backend.set_enabled(enabled);
            if !enabled {
                queue.drop_motion_sensor_devices_and_events();
            }
        }
        sync_extra_devices(&mut self.devices, &queue.extra_devices);
    }

    fn motion_sensor_permission(&self) -> Option<MotionSensorPermission> {
        let queue = self.queue.lock().expect("input queue lock poisoned");
        queue.motion_sensors.as_ref().map(|backend| backend.permission())
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) fn pointer_button_name(button: i16) -> Option<&'static str> {
    match button {
        0 => Some("LeftButton"),
        1 => Some("MiddleButton"),
        2 => Some("RightButton"),
        3 => Some("Button4"),
        4 => Some("Button5"),
        _ => None,
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) fn dom_key_code_to_control_name(code: &str) -> Option<&'static str> {
    KEY_NAMES.iter().copied().find(|name| *name == code)
}

#[cfg(target_arch = "wasm32")]
pub(super) fn queue_input(
    input_queue: &SharedInputQueue,
    control_path: impl Into<std::borrow::Cow<'static, str>>,
    value: InputValue,
) {
    input_queue
        .lock()
        .expect("input queue lock poisoned")
        .push_control(QueuedInputEvent {
            device_id: KEYBOARD_DEVICE_ID,
            control_path: control_path.into(),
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

const TOUCH_DELTA_PATHS: [&str; MAX_FINGERS] = [
    "TouchScreen/Finger0/Delta",
    "TouchScreen/Finger1/Delta",
    "TouchScreen/Finger2/Delta",
    "TouchScreen/Finger3/Delta",
    "TouchScreen/Finger4/Delta",
    "TouchScreen/Finger5/Delta",
    "TouchScreen/Finger6/Delta",
    "TouchScreen/Finger7/Delta",
    "TouchScreen/Finger8/Delta",
    "TouchScreen/Finger9/Delta",
];

pub(super) fn emit_touch_control_events(
    slot: usize,
    kind: TouchKind,
    position: [f32; 2],
    previous_position: [f32; 2],
    pressure: Option<f32>,
    mut emit: impl FnMut(&'static str, InputValue),
) {
    if kind != TouchKind::Canceled {
        emit(
            TOUCH_POSITION_PATHS[slot],
            InputValue::Vector2(Vector2::from_array(position)),
        );
        if matches!(kind, TouchKind::Moved | TouchKind::Ended) {
            emit(
                TOUCH_DELTA_PATHS[slot],
                InputValue::Vector2(Vector2::new(
                    position[0] - previous_position[0],
                    position[1] - previous_position[1],
                )),
            );
        }
        if let Some(pressure) = pressure {
            emit(TOUCH_PRESSURE_PATHS[slot], InputValue::Axis(pressure));
        }
    }
    emit(TOUCH_PHASE_PATHS[slot], InputValue::Axis(kind.phase_code()));
}

/// The window pointer identity of one finger slot. Slot 0 is not the mouse:
/// [`PointerId::MOUSE`] is reserved, so contacts number from one and a
/// touch never collapses onto the cursor.
pub(super) fn touch_pointer_id(slot: usize) -> PointerId {
    PointerId(slot as u64 + 1)
}

/// Translate one platform touch contact into the per-window pointer events the
/// window frame retains.
///
/// A contact is a pointer with its own identity: it reports where it is and
/// what force it carries, and its life as a press begins and ends with the
/// contact. A canceled contact is already gone, so it only cancels its press --
/// its last location says nothing about where the finger went, and it never
/// let go.
pub(super) fn touch_window_events(
    slot: usize,
    kind: TouchKind,
    position: [f32; 2],
    pressure: Option<f32>,
) -> Vec<WindowEventKind> {
    let pointer = touch_pointer_id(slot);
    let moved = WindowEventKind::PointerMoved {
        pointer,
        kind: PointerKind::Touch,
        x: position[0],
        y: position[1],
        // A touch that reports no force still holds the screen: the pointer
        // derives full pressure from the contact it is holding.
        pressure,
    };
    let contact = |pressed| WindowEventKind::PointerButton {
        pointer,
        kind: PointerKind::Touch,
        button: PointerButton::Left,
        pressed,
    };
    match kind {
        TouchKind::Began => vec![moved, contact(true)],
        TouchKind::Moved => vec![moved],
        TouchKind::Ended => vec![moved, contact(false)],
        TouchKind::Canceled => vec![WindowEventKind::PointerCancel {
            pointer,
            kind: PointerKind::Touch,
        }],
    }
}

/// Where a browser pointer event at CSS `offset` in the canvas lands in the
/// window: the offset times `device_pixel_ratio`, where winit places the
/// mouse, whatever scale the canvas renders at. A finger and the mouse at
/// one spot then press the same element there.
#[cfg(any(target_arch = "wasm32", test))]
pub(super) fn web_window_pointer_position(offset: [f64; 2], device_pixel_ratio: f64) -> [f32; 2] {
    [
        (offset[0] * device_pixel_ratio) as f32,
        (offset[1] * device_pixel_ratio) as f32,
    ]
}

/// The window events for one browser pointer event of a `pointer_type`
/// pointer in `phase` at window `position`, which winit leaves out.
///
/// winit reports no finger on the web, so a finger holding finger slot
/// `slot` is the window's touch pointer of that slot, as a native contact
/// is. winit reports a mouse's and a pen's presses as the mouse's but not
/// their cancel, which ends the mouse's press.
#[cfg(any(target_arch = "wasm32", test))]
pub(super) fn web_window_pointer_events(
    pointer_type: &str,
    phase: TouchKind,
    slot: Option<usize>,
    position: [f32; 2],
    pressure: Option<f32>,
) -> Vec<WindowEventKind> {
    if pointer_type == "touch" {
        return slot.map_or_else(Vec::new, |slot| touch_window_events(slot, phase, position, pressure));
    }
    if phase == TouchKind::Canceled {
        return vec![WindowEventKind::PointerCancel {
            pointer: PointerId::MOUSE,
            kind: PointerKind::Mouse,
        }];
    }
    Vec::new()
}

/// Translate one winit wheel report into the window event the frame retains.
///
/// A line delta counts in lines and a pixel delta in physical pixels. The sign
/// is winit's: a positive delta moves the content right and down. So is the
/// phase: a notched wheel and the web report every movement as moved, while a
/// trackpad on macOS or Wayland opens and closes its gesture.
pub(super) fn wheel_window_event(delta: MouseScrollDelta, phase: TouchPhase) -> WindowEventKind {
    let (unit, delta_x, delta_y) = match delta {
        MouseScrollDelta::LineDelta(x, y) => (WindowWheelUnit::Lines, x, y),
        MouseScrollDelta::PixelDelta(position) => (WindowWheelUnit::Pixels, position.x as f32, position.y as f32),
    };
    WindowEventKind::PointerWheel {
        pointer: PointerId::MOUSE,
        kind: PointerKind::Mouse,
        unit,
        phase: match phase {
            TouchPhase::Started => WindowWheelPhase::Started,
            TouchPhase::Moved => WindowWheelPhase::Moved,
            TouchPhase::Ended => WindowWheelPhase::Ended,
            TouchPhase::Cancelled => WindowWheelPhase::Cancelled,
        },
        delta_x,
        delta_y,
    }
}

/// The window event for the cursor leaving a window.
///
/// A native window keeps following a cursor that leaves holding a button until
/// it lets go. An HTML canvas reports no move or release once the cursor is
/// outside it, so on the web leaving ends the press.
pub(super) fn pointer_left_window_event() -> WindowEventKind {
    WindowEventKind::PointerLeft {
        pointer: PointerId::MOUSE,
        ends_press: cfg!(target_arch = "wasm32"),
    }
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
    if can_allocate && let Some(slot) = slots.iter().position(|s| s.is_none()) {
        slots[slot] = Some(id);
        return Some(slot);
    }
    None
}

/// Whether the platform reports AltGr as Ctrl+Alt. Windows does, and so do
/// browsers running on it; elsewhere AltGr is a separate level.
pub(super) const ALTGR_REPORTS_CTRL_ALT: bool = cfg!(any(target_os = "windows", target_arch = "wasm32"));

/// Whether a key press held with `modifiers` is a command chord rather than
/// typing. Ctrl+Alt still types where it stands for AltGr.
pub(super) fn is_command_chord(modifiers: ModifiersState, altgr_reports_ctrl_alt: bool) -> bool {
    let altgr = altgr_reports_ctrl_alt && modifiers.alt_key();
    modifiers.super_key() || (modifiers.control_key() && !altgr)
}

pub(super) fn is_text_input(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|ch| !ch.is_control())
}

pub(super) fn keycode_to_control_name(key: KeyCode) -> &'static str {
    KEY_CODES
        .iter()
        .position(|code| *code == key)
        .map_or("Unknown", |index| KEY_NAMES[index])
}

/// The keyboard control a key event names: its physical key's, else Enter
/// for a key with no physical code that means Enter or types a line break,
/// as the return key of a soft keyboard on iOS or in a mobile browser does.
pub(super) fn key_control_name(physical: PhysicalKey, logical: &Key) -> &'static str {
    let name = match physical {
        PhysicalKey::Code(code) => keycode_to_control_name(code),
        PhysicalKey::Unidentified(_) => match logical {
            Key::Named(NamedKey::Enter) => "Enter",
            Key::Character(text) if text == "\n" || text == "\r" => "Enter",
            _ => "Unknown",
        },
    };
    if name == "Unknown" { "Unidentified" } else { name }
}

#[cfg(test)]
#[path = "../tests/event_loop/input/keyboard_modifier_tests/mod.rs"]
mod keyboard_modifier_tests;

#[cfg(test)]
#[path = "../tests/event_loop/input/key_names.rs"]
mod key_names;

#[cfg(test)]
#[path = "../tests/event_loop/input/builtin_layouts.rs"]
mod builtin_layouts;

#[cfg(test)]
#[path = "../tests/event_loop/input/key_labels.rs"]
mod key_labels;
