//! Internal per-frame routed pointer and keyboard step structures constructed
//! directly from [`WindowFramesFeed`](acacia_input_core::window_feed::WindowFramesFeed)
//! and [`InputResource`](acacia_input::InputResource).

use acacia_input::ui_bridge::InputDeviceKind;
use acacia_ui_api::abi::UIUnitScalar;
use acacia_ui_api::action::UIEventPhase;
use acacia_ui_api::ids::UIPointerId;
use acacia_ui_api::input::{
    UIActionModifiers, UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerType, UIWheelDeltaMode,
};
use acacia_ui_api::navigation::UIFocusDirection;
use acacia_ui_mount::systems::window_hit::UIPointerSample;

/// Three-dimensional pointer ray in world space (for world-space / XR canvases).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct UIInputRay {
    pub(crate) origin: [f32; 3],
    pub(crate) direction: [f32; 3],
}

/// Wheel gesture phase projected into UI scrolling terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UIInputWheelPhase {
    Started,
    Moved,
    Ended,
    Cancelled,
}

/// One wheel report: how far it scrolls, and what the platform reported.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct UIInputWheel {
    pub(crate) phase: UIInputWheelPhase,
    /// Logical window pixels the report scrolls; a positive value moves the
    /// content under the pointer right and down.
    pub(crate) travel: [f32; 2],
    /// The report counted in `delta_mode` units, with the sign of `travel`.
    pub(crate) raw_delta: [f32; 2],
    pub(crate) delta_mode: UIWheelDeltaMode,
}

/// One pointer's facts for a single routed input step, in logical window units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct UIInputPointerFrame {
    pub(crate) pointer: UIPointerId,
    pub(crate) pointer_type: UIPointerType,
    pub(crate) pressure: UIUnitScalar,
    pub(crate) position: [f32; 2],
    pub(crate) delta: [f32; 2],
    pub(crate) ray: Option<UIInputRay>,
    pub(crate) any_held: bool,
    pub(crate) down: Option<UIPointerButton>,
    pub(crate) up: Option<UIPointerButton>,
    /// The button whose press ended this step without the pointer letting
    /// go: the platform cancelled it. Never set together with `up`.
    pub(crate) cancel: Option<UIPointerButton>,
    pub(crate) buttons: UIPointerButtons,
    pub(crate) click_count: u32,
    pub(crate) away: bool,
}

impl UIInputPointerFrame {
    /// An idle reported-nothing pointer for windows without pointer activity.
    pub(crate) fn none_reported() -> Self {
        Self {
            pointer: UIPointerId::new(1),
            pointer_type: UIPointerType::Mouse,
            pressure: UIUnitScalar::ZERO,
            position: [0.0, 0.0],
            delta: [0.0, 0.0],
            ray: None,
            any_held: false,
            down: None,
            up: None,
            cancel: None,
            buttons: UIPointerButtons::EMPTY,
            click_count: 1,
            away: true,
        }
    }

    pub(crate) fn facts(self, button: UIPointerButton, delta: [f32; 2]) -> UIPointerFacts {
        UIPointerFacts {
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

    pub(crate) fn hit_sample(&self) -> UIPointerSample {
        UIPointerSample {
            pointer: self.pointer,
            position: self.position,
            ray: self.ray.map(|ray| (ray.origin, ray.direction)),
            away: self.away,
        }
    }
}

/// One step's pointer snapshot across all pointers on a window.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct UIInputPointerStep {
    pub(crate) all: Vec<UIInputPointerFrame>,
    pub(crate) primary: usize,
    pub(crate) wheels: Vec<UIInputWheel>,
    pub(crate) edge: Option<usize>,
}

impl UIInputPointerStep {
    pub(crate) fn new(mut all: Vec<UIInputPointerFrame>) -> Self {
        let primary = primary_pointer(&all).unwrap_or_else(|| {
            all.push(UIInputPointerFrame::none_reported());
            all.len() - 1
        });
        Self {
            all,
            primary,
            wheels: Vec::new(),
            edge: None,
        }
    }

    pub(crate) fn primary_frame(&self) -> UIInputPointerFrame {
        self.all[self.primary]
    }

    pub(crate) fn at_rest(&self) -> Self {
        Self {
            all: self
                .all
                .iter()
                .map(|frame| UIInputPointerFrame {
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

fn primary_pointer(pointers: &[UIInputPointerFrame]) -> Option<usize> {
    let mut live: Option<usize> = None;
    for (index, pointer) in pointers.iter().enumerate() {
        if pointer.pointer_type == UIPointerType::Mouse {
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

/// Semantic stepping action resolved from keyboard input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UIInputStepOp {
    Increment,
    Decrement,
    PageIncrement,
    PageDecrement,
    Home,
    End,
}

/// Undo/redo action resolved from keyboard input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UIInputHistoryStep {
    Back,
    Forward,
}

/// Clipboard intent resolved from keyboard input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UIInputClipboardIntent {
    Copy,
    Cut,
    Paste,
}

/// Editing key commands kept non-rebindable while a text-input claim is active.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct UIInputTextEditKeys {
    pub(crate) backspace: bool,
    pub(crate) delete: bool,
    pub(crate) left: bool,
    pub(crate) right: bool,
    pub(crate) up: bool,
    pub(crate) down: bool,
    pub(crate) home: bool,
    pub(crate) end: bool,
    pub(crate) extend: bool,
    pub(crate) word: bool,
}

/// Committed text or IME composition event delivered to text inputs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum UIInputTextEvent {
    CompositionStarted,
    CompositionUpdated {
        text: String,
        selection: Option<(usize, usize)>,
    },
    Committed(String),
    /// Text produced by the associated key press.
    KeyText(String),
    CompositionEnded,
}

/// Retained IME composition state for one window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct UIInputComposition {
    pub(crate) active: bool,
    pub(crate) preedit: String,
    pub(crate) selection: Option<(usize, usize)>,
}

/// One key transition emitted as a semantic `UIEventId::Key` action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UIInputKeyTransition {
    pub(crate) key: String,
    pub(crate) phase: UIEventPhase,
    pub(crate) modifiers: UIActionModifiers,
}

/// One keyboard/action step built for a window.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct UIInputKeyStep {
    pub(crate) pointer_sequence: usize,
    pub(crate) modifiers: UIActionModifiers,
    pub(crate) select_all: bool,
    pub(crate) text_events: Vec<UIInputTextEvent>,
    pub(crate) composition: UIInputComposition,
    pub(crate) edit_keys: UIInputTextEditKeys,
    pub(crate) clipboard: Option<UIInputClipboardIntent>,
    pub(crate) history: Option<UIInputHistoryStep>,
    pub(crate) step: Option<UIInputStepOp>,
    pub(crate) navigation: Option<UIFocusDirection>,
    pub(crate) alt_navigation: Option<UIFocusDirection>,
    /// Semantic `UI/Submit` (Enter, Gamepad South, or rebound Submit).
    pub(crate) submit: bool,
    /// Control activation (`Enter`, `Space`, or `UI/Submit`) when not typing text.
    pub(crate) submit_activate: bool,
    /// Whether `submit` came from an Enter key press (for multiline newline insertion).
    pub(crate) submit_is_newline: bool,
    /// Semantic `UI/Cancel` (Escape, Gamepad East, or rebound Cancel).
    pub(crate) cancel: bool,
    /// The key transition to dispatch before this step's defaults.
    pub(crate) key_event: Option<UIInputKeyTransition>,
    pub(crate) submit_from_keyboard: bool,
    /// The `ContextMenu` key or `Shift+F10` asked for the focused element's
    /// context menu.
    pub(crate) context_menu: bool,
}

/// Complete per-window input snapshot built for UI routing.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct UIInputWindowFrame {
    pub(crate) window: u64,
    pub(crate) focus_lost: bool,
    pub(crate) start: UIInputPointerStep,
    pub(crate) pointer_steps: Vec<UIInputPointerStep>,
    pub(crate) key_steps: Vec<UIInputKeyStep>,
    pub(crate) active_device_kind: InputDeviceKind,
}
