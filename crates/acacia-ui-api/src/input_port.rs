//! The port between `acacia-input` (owner of raw frames, multi-tap click counts,
//! gestures, input contexts, and window cursor resolution) and `acacia-ui-input`.
//!
//! UI states what it needs here; `acacia-input` fills it without learning any
//! UI internals beyond this port.

use std::sync::Arc;

/// EarlyUpdate schedule set where window backends feed raw input frames.
pub const UI_WINDOW_INPUT_FEED_SET: &str = "ui_window_input_feed";
/// EarlyUpdate schedule set where `acacia-input` polls and reduces input state.
pub const INPUT_POLL_SET: &str = "input_poll";
/// EarlyUpdate schedule set where UI consumes input frames and emits actions/claims.
pub const UI_EARLY_INPUT_SET: &str = "ui_early_input";
/// EarlyUpdate schedule set where `acacia-input` applies UI claims and cursor requests.
pub const INPUT_EARLY_UI_CONTEXT_SYNC_SET: &str = "input_early_ui_context_sync";
/// EarlyUpdate schedule set where the window backend applies resolved cursor commands.
pub const UI_EARLY_CURSOR_SYNC_SET: &str = "ui_early_cursor_sync";
/// LateUpdate schedule set where UI publishes updated context claims after layout.
pub const UI_LATE_CONTEXT_CLAIMS_SET: &str = "ui_late_context_claims";
/// LateUpdate schedule set where `acacia-input` applies post-layout UI claims and cursors.
pub const INPUT_LATE_UI_CONTEXT_SYNC_SET: &str = "input_late_ui_context_sync";
/// LateUpdate schedule set where the window backend applies post-layout cursor commands.
pub const UI_LATE_CURSOR_SYNC_SET: &str = "ui_late_cursor_sync";
/// LateUpdate schedule set running UI semantics, snapshots, audio cues, and motion after cursor sync.
pub const UI_POST_CURSOR_SET: &str = "ui_post_cursor";

#[cfg(feature = "ecs")]
use acacia_ecs::Resource;

use crate::abi::UiUnitScalar;
use crate::action::{UiActionPinch, UiEventPhase};
use crate::ids::UiPointerId;
use crate::input::{
    UiActionModifiers, UiCursorIcon, UiPointerButton, UiPointerButtons, UiPointerFacts, UiPointerType, UiWheelDeltaMode,
};
use crate::navigation::UiFocusDirection;

/// Three-dimensional pointer ray in world space (for world-space / XR canvases).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UiInputRay {
    pub origin: [f32; 3],
    pub direction: [f32; 3],
}

/// Wheel gesture phase projected into UI scrolling terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiInputWheelPhase {
    Started,
    Moved,
    Ended,
    Cancelled,
}

/// One wheel report: how far it scrolls, and what the platform reported.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiInputWheel {
    pub phase: UiInputWheelPhase,
    /// Logical window pixels the report scrolls; a positive value moves the
    /// content under the pointer right and down.
    pub travel: [f32; 2],
    /// The report counted in `delta_mode` units, with the sign of `travel`.
    pub raw_delta: [f32; 2],
    pub delta_mode: UiWheelDeltaMode,
}

/// One pointer's facts for a single routed input step, in logical window units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiInputPointerFrame {
    pub pointer: UiPointerId,
    pub pointer_type: UiPointerType,
    pub pressure: UiUnitScalar,
    pub position: [f32; 2],
    pub delta: [f32; 2],
    pub ray: Option<UiInputRay>,
    pub any_held: bool,
    pub down: Option<UiPointerButton>,
    pub up: Option<UiPointerButton>,
    /// The button whose press ended this step without the pointer letting
    /// go: the platform cancelled it. Never set together with `up`.
    pub cancel: Option<UiPointerButton>,
    pub buttons: UiPointerButtons,
    pub click_count: u32,
    pub away: bool,
}

impl UiInputPointerFrame {
    /// An idle reported-nothing pointer for windows without pointer activity.
    pub fn none_reported() -> Self {
        Self {
            pointer: UiPointerId::new(1),
            pointer_type: UiPointerType::Mouse,
            pressure: UiUnitScalar::ZERO,
            position: [0.0, 0.0],
            delta: [0.0, 0.0],
            ray: None,
            any_held: false,
            down: None,
            up: None,
            cancel: None,
            buttons: UiPointerButtons::EMPTY,
            click_count: 1,
            away: true,
        }
    }

    pub fn facts(self, button: UiPointerButton, delta: [f32; 2]) -> UiPointerFacts {
        UiPointerFacts {
            pointer: self.pointer,
            pointer_type: self.pointer_type,
            button,
            buttons: self.buttons,
            window_x: self.position[0],
            window_y: self.position[1],
            delta_x: delta[0],
            delta_y: delta[1],
            pressure: self.pressure,
            click_count: self.click_count.max(1),
        }
    }
}

/// One step's pointer snapshot across all pointers on a window.
#[derive(Clone, Debug, PartialEq)]
pub struct UiInputPointerStep {
    pub all: Vec<UiInputPointerFrame>,
    pub primary: usize,
    pub wheels: Vec<UiInputWheel>,
    pub edge: Option<usize>,
}

impl UiInputPointerStep {
    pub fn new(mut all: Vec<UiInputPointerFrame>) -> Self {
        let primary = primary_pointer(&all).unwrap_or_else(|| {
            all.push(UiInputPointerFrame::none_reported());
            all.len() - 1
        });
        Self {
            all,
            primary,
            wheels: Vec::new(),
            edge: None,
        }
    }

    pub fn primary_frame(&self) -> UiInputPointerFrame {
        self.all[self.primary]
    }

    pub fn at_rest(&self) -> Self {
        Self {
            all: self
                .all
                .iter()
                .map(|frame| UiInputPointerFrame {
                    delta: [0.0; 2],
                    down: None,
                    up: None,
                    cancel: None,
                    ..*frame
                })
                .collect(),
            primary: self.primary,
            wheels: Vec::new(),
            edge: None,
        }
    }
}

fn primary_pointer(pointers: &[UiInputPointerFrame]) -> Option<usize> {
    let mut live: Option<usize> = None;
    for (index, pointer) in pointers.iter().enumerate() {
        if pointer.pointer_type == UiPointerType::Mouse {
            return Some(index);
        }
        let active = pointer.any_held
            || pointer.delta != [0.0, 0.0]
            || pointer.down.is_some()
            || pointer.up.is_some()
            || pointer.cancel.is_some();
        if active && live.is_none_or(|current| pointer.pointer < pointers[current].pointer) {
            live = Some(index);
        }
    }
    live
}

/// Semantic stepping action resolved by `acacia-input`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiInputStepOp {
    Increment,
    Decrement,
    PageIncrement,
    PageDecrement,
    Home,
    End,
}

/// Undo/redo action resolved by `acacia-input`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiInputHistoryStep {
    Back,
    Forward,
}

/// Clipboard intent resolved by `acacia-input`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiInputClipboardIntent {
    Copy,
    Cut,
    Paste,
}

/// Editing key commands kept non-rebindable while a text-input claim is active.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UiInputTextEditKeys {
    pub backspace: bool,
    pub delete: bool,
    pub left: bool,
    pub right: bool,
    pub up: bool,
    pub down: bool,
    pub home: bool,
    pub end: bool,
    pub extend: bool,
    pub word: bool,
}

impl UiInputTextEditKeys {
    pub fn any(self) -> bool {
        self.backspace || self.delete || self.left || self.right || self.up || self.down || self.home || self.end
    }
}

/// Committed text or IME composition event forwarded through the port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiInputTextEvent {
    CompositionStarted,
    CompositionUpdated {
        text: String,
        selection: Option<(usize, usize)>,
    },
    Committed(String),
    CompositionEnded,
}

/// Retained IME composition state for one window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiInputComposition {
    pub active: bool,
    pub preedit: String,
    pub selection: Option<(usize, usize)>,
}

/// A raw key press paired with modifiers, used for matching authored
/// `aria-keyshortcuts` attributes and `acacia-key-claims`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiInputKeyPress {
    pub key: String,
    pub modifiers: UiActionModifiers,
}

/// One key transition emitted as a semantic `UiEventId::Key` action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiInputKeyTransition {
    pub key: String,
    pub phase: UiEventPhase,
    pub modifiers: UiActionModifiers,
}

/// Semantic purpose of a claimed text input field, mirrored from `acacia-window`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum UiTextInputPurpose {
    #[default]
    Text = 0,
    Number = 1,
    Decimal = 2,
    Email = 3,
    Url = 4,
    Password = 5,
    Search = 6,
    Phone = 7,
}

/// High-level category of the active UI-driving input device.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum UiInputDeviceKind {
    #[default]
    KeyboardMouse = 0,
    Gamepad = 1,
    Touch = 2,
    Other = 3,
}

/// Screen flow entry published to the input crate to maintain `ContextStack` entries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiScreenContextClaim {
    pub screen_id: u64,
    pub priority: i32,
    pub name: String,
    pub map: String,
    pub modal: bool,
}

/// Resolved binding display label and glyph asset for an authored `<kbd acacia-input-action>` element.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiInputPromptInfo {
    pub action: String,
    pub scheme: Option<String>,
    pub active_scheme: Option<String>,
    pub device_id: Option<u32>,
    pub device_kind: UiInputDeviceKind,
    pub control_path: Option<String>,
    pub display_name: String,
    pub glyph_asset_id: Option<[u8; 16]>,
}

/// One keyboard/action step filled by `acacia-input` for a window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiInputKeyStep {
    pub pointer_sequence: usize,
    pub modifiers: UiActionModifiers,
    pub select_all: bool,
    pub text_events: Vec<UiInputTextEvent>,
    pub composition: UiInputComposition,
    pub edit_keys: UiInputTextEditKeys,
    pub clipboard: Option<UiInputClipboardIntent>,
    pub history: Option<UiInputHistoryStep>,
    pub step: Option<UiInputStepOp>,
    pub navigation: Option<UiFocusDirection>,
    pub alt_navigation: Option<UiFocusDirection>,
    /// Semantic `UI/Submit` (Enter, Gamepad South, or rebound Submit).
    pub submit: bool,
    /// Control activation (`Enter`, `Space`, or `UI/Submit`) when not typing text.
    pub submit_activate: bool,
    /// Whether `submit` came from an Enter key press (for multiline newline insertion).
    pub submit_is_newline: bool,
    /// Semantic `UI/Cancel` (Escape, Gamepad East, or rebound Cancel).
    pub cancel: bool,
    /// Keys pressed this step (for authored `aria-keyshortcuts` and `acacia-key-claims`).
    pub pressed_keys: Vec<UiInputKeyPress>,
    /// Key transitions (`Start`, `End`, `Cancel`) to publish via `UiEventId::Key`.
    pub key_events: Vec<UiInputKeyTransition>,
    pub submit_from_keyboard: bool,
    /// The `ContextMenu` key or `Shift+F10` asked for the focused element's
    /// context menu.
    pub context_menu: bool,
}

/// Complete per-window input snapshot built by `acacia-input` for UI routing.
#[derive(Clone, Debug, PartialEq)]
pub struct UiInputWindowFrame {
    pub window: u64,
    pub scale_factor: f32,
    pub focus_lost: bool,
    pub held_modifiers: UiActionModifiers,
    pub start: UiInputPointerStep,
    pub pointer_steps: Vec<UiInputPointerStep>,
    pub key_steps: Vec<UiInputKeyStep>,
    pub active_device_kind: UiInputDeviceKind,
    pub active_scheme: Option<String>,
    /// Whether the secondary button opens a context menu as it goes down, as
    /// on macOS and Linux desktops, rather than as it comes up, as on Windows.
    pub context_menu_on_press: bool,
}

/// Per-contact input handed from UI hit-testing into `acacia-input`'s shared
/// gesture recognizer.
#[derive(Clone, Copy, Debug)]
pub struct UiGestureContactInput {
    pub pointer: UiPointerId,
    pub pointer_type: UiPointerType,
    pub node: u32,
    pub position: [f32; 2],
    pub buttons: UiPointerButtons,
    pub pressure: UiUnitScalar,
    pub click_count: u32,
    pub down: bool,
    pub held: bool,
    pub disclosure: bool,
    pub spent_by_drag: bool,
    pub can_pan_x: bool,
    pub can_pan_y: bool,
    pub can_pinch: bool,
}

/// Tree callbacks UI answers for `acacia-input`'s shared gesture recognizer
/// without leaking DOM internals into `acacia-input`.
pub trait UiGestureEnv {
    fn accepts_input(&self, node: u32) -> bool;
    fn common_ancestor(&self, a: u32, b: u32) -> u32;
    fn release_lands(&self, node: u32, position: [f32; 2]) -> bool;
}

/// Gesture event emitted by `acacia-input`'s gesture recognizer through the port.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UiGestureEvent {
    Pinch {
        phase: UiEventPhase,
        node: u32,
        /// The two contacts pinching.
        pointers: [UiPointerId; 2],
        pinch: UiActionPinch,
    },
    Pan {
        phase: UiEventPhase,
        node: u32,
        facts: UiPointerFacts,
    },
    Tap {
        node: u32,
        disclosure: bool,
        facts: UiPointerFacts,
    },
}

/// Pan scroll feed back into UI scroll boxes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum UiPanned {
    #[default]
    Nothing,
    Moved(u32, [f32; 2]),
    Lifted,
    Resting,
}

/// Recognized gestures and pan scroll outcome for one frame of one canvas.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiGestureOutput {
    pub events: Vec<UiGestureEvent>,
    pub panned: UiPanned,
}

/// Backend interface filled by `acacia-input` to execute shared pan/pinch/tap
/// gesture recognition for UI canvases.
pub trait UiGesturePort: Send + Sync {
    fn recognize(
        &mut self,
        canvas_key: u64,
        pointers: &[UiInputPointerFrame],
        contacts: &[UiGestureContactInput],
        env: &dyn UiGestureEnv,
    ) -> UiGestureOutput;

    fn release_to_drag(&mut self, canvas_key: u64, pointer: UiPointerId);
    fn forget_nodes(&mut self, canvas_key: u64, nodes: &[u32]);
    fn clear_canvas(&mut self, canvas_key: u64);
}

#[derive(Default)]
struct NoopGesturePort;

impl UiGesturePort for NoopGesturePort {
    fn recognize(
        &mut self,
        _canvas_key: u64,
        _pointers: &[UiInputPointerFrame],
        _contacts: &[UiGestureContactInput],
        _env: &dyn UiGestureEnv,
    ) -> UiGestureOutput {
        UiGestureOutput::default()
    }

    fn release_to_drag(&mut self, _canvas_key: u64, _pointer: UiPointerId) {}
    fn forget_nodes(&mut self, _canvas_key: u64, _nodes: &[u32]) {}
    fn clear_canvas(&mut self, _canvas_key: u64) {}
}

/// Cursor appearance request submitted by UI onto its input context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiCursorRequest {
    Icon(UiCursorIcon),
    Image {
        rgba: Arc<[u8]>,
        width: u16,
        height: u16,
        hotspot: [u16; 2],
        fallback: UiCursorIcon,
    },
}

/// Per-window UI context claim and cursor request returned to `acacia-input`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiWindowReport {
    pub window: u64,
    pub focused: bool,
    pub modal_active: bool,
    pub text_input_claimed: bool,
    pub claims_all_keys: bool,
    pub claimed_keys: Vec<String>,
    pub owns_pointer: bool,
    pub cursor_request: Option<UiCursorRequest>,
    pub text_input_purpose: UiTextInputPurpose,
    pub screens: Vec<UiScreenContextClaim>,
}

/// A text editing command addressed to a window's focused text field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiInputTextEditCommand {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
}

/// The shared ECS resource mediating `acacia-input` and `acacia-ui-input`.
pub struct UiInputPort {
    pub frames: Vec<UiInputWindowFrame>,
    pub reports: Vec<UiWindowReport>,
    pub pending_forget_nodes: Vec<(u64, Vec<u32>)>,
    pub pending_text_edits: Vec<(u64, UiInputTextEditCommand)>,
    pub backend_installed: bool,
    pub ui_installed: bool,
    gesture_port: Box<dyn UiGesturePort>,
    pub prompts: Vec<UiInputPromptInfo>,
    pub active_scheme: Option<String>,
    pub active_device_kind: UiInputDeviceKind,
    pub native_touch_osk_active: bool,
}

impl Default for UiInputPort {
    fn default() -> Self {
        Self {
            frames: Vec::new(),
            reports: Vec::new(),
            pending_forget_nodes: Vec::new(),
            pending_text_edits: Vec::new(),
            backend_installed: false,
            ui_installed: false,
            gesture_port: Box::new(NoopGesturePort),
            prompts: Vec::new(),
            active_scheme: None,
            active_device_kind: UiInputDeviceKind::KeyboardMouse,
            native_touch_osk_active: false,
        }
    }
}

#[cfg(feature = "ecs")]
impl Resource for UiInputPort {}

impl UiInputPort {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_gesture_port(&mut self, port: Box<dyn UiGesturePort>) {
        self.backend_installed = true;
        self.gesture_port = port;
    }

    pub fn window_frame(&self, window: u64) -> Option<&UiInputWindowFrame> {
        self.frames.iter().find(|frame| frame.window == window)
    }

    pub fn submit_reports(&mut self, reports: Vec<UiWindowReport>) {
        self.reports = reports;
    }

    pub fn recognize_gestures(
        &mut self,
        canvas_key: u64,
        pointers: &[UiInputPointerFrame],
        contacts: &[UiGestureContactInput],
        env: &dyn UiGestureEnv,
    ) -> UiGestureOutput {
        self.flush_forgotten_nodes();
        self.gesture_port.recognize(canvas_key, pointers, contacts, env)
    }

    pub fn release_to_drag(&mut self, canvas_key: u64, pointer: UiPointerId) {
        self.gesture_port.release_to_drag(canvas_key, pointer);
    }

    pub fn queue_forget_nodes(&mut self, canvas_key: u64, nodes: Vec<u32>) {
        if !nodes.is_empty() {
            self.pending_forget_nodes.push((canvas_key, nodes));
        }
    }

    pub fn clear_canvas_gestures(&mut self, canvas_key: u64) {
        self.gesture_port.clear_canvas(canvas_key);
    }

    pub fn flush_forgotten_nodes(&mut self) {
        for (canvas_key, nodes) in self.pending_forget_nodes.drain(..) {
            self.gesture_port.forget_nodes(canvas_key, &nodes);
        }
    }
}

impl UiInputPort {
    /// Publish resolved control prompt entries and active scheme/device category for `<kbd acacia-input-action>`.
    pub fn set_prompts(
        &mut self,
        active_scheme: Option<String>,
        active_device_kind: UiInputDeviceKind,
        prompts: Vec<UiInputPromptInfo>,
    ) {
        self.active_scheme = active_scheme;
        self.active_device_kind = active_device_kind;
        self.prompts = prompts;
    }

    /// Resolve prompt display name and glyph metadata for `action` (and optional explicit `scheme`).
    pub fn resolve_prompt(&self, action: &str, scheme: Option<&str>) -> Option<&UiInputPromptInfo> {
        let requested = scheme.map(str::trim).filter(|s| !s.is_empty());
        if let Some(target_scheme) = requested {
            return self
                .prompts
                .iter()
                .find(|entry| entry.action == action && entry.scheme.as_deref() == Some(target_scheme))
                .or_else(|| {
                    self.prompts.iter().find(|entry| {
                        entry.action == action
                            && entry
                                .scheme
                                .as_deref()
                                .is_some_and(|s| s.eq_ignore_ascii_case(target_scheme))
                    })
                });
        }
        self.prompts
            .iter()
            .find(|entry| entry.action == action && entry.scheme.is_none())
            .or_else(|| self.prompts.iter().find(|entry| entry.action == action))
    }

    pub fn set_native_touch_osk_active(&mut self, active: bool) {
        self.native_touch_osk_active = active;
    }

    pub fn native_touch_osk_active(&self) -> bool {
        self.native_touch_osk_active
    }

    pub fn active_device_kind(&self) -> UiInputDeviceKind {
        self.active_device_kind
    }

    pub fn active_scheme(&self) -> Option<&str> {
        self.active_scheme.as_deref()
    }

    pub fn prompts(&self) -> &[UiInputPromptInfo] {
        &self.prompts
    }
}

#[cfg(test)]
#[path = "tests/input_port/mod.rs"]
mod tests;
