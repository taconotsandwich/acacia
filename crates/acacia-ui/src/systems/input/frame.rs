//! This frame's raw input, read once and in the shape UI routing consumes.
//!
//! Pointer facts come from the window they happened on: `acacia-window` retains
//! one snapshot per window, and routing reads the pointer identities, kinds,
//! positions, buttons and pressures it holds. Coordinates are logical window
//! units -- the physical position divided by that window's display scale.
//! Keyboard facts come from the gameplay input state, whose modifiers and edit
//! keys are resolved through the control-path interner, so the semantic action
//! a UI publishes never carries a device-specific control number.
//!
//! Which canvases a window holds, and the order the pointer meets them in, is
//! read here too: it is a fact about this frame's world rather than a decision
//! routing makes.

use std::collections::BTreeMap;

use acacia_input::raw::{TextComposition, TextInputEvent};
use acacia_ui_api::{
    UiActionModifiers, UiFocusDirection, UiPointerButton, UiPointerButtons, UiPointerId,
    UiPointerType, UiUnitScalar,
};
use acacia_window::{
    WindowInputFrames, WindowMouseButton, WindowPointer, WindowPointerId, WindowPointerKind,
};

use super::*;

/// Everything one frame's pointer contributes to routing.
#[derive(Clone, Copy)]
pub(super) struct PointerFrame {
    /// Identity of the pointer this frame describes.
    pub(super) pointer: UiPointerId,
    /// Device kind behind it.
    pub(super) pointer_type: UiPointerType,
    /// Contact pressure, as the device reports it.
    pub(super) pressure: UiUnitScalar,
    /// Position in logical window units.
    pub(super) position: [f32; 2],
    /// Movement since the previous frame, in logical window units.
    pub(super) delta: [f32; 2],
    /// Whether any button is held.
    pub(super) any_held: bool,
    /// Button pressed this frame.
    pub(super) down: Option<UiPointerButton>,
    /// Button released this frame.
    pub(super) up: Option<UiPointerButton>,
    /// Buttons held this frame.
    pub(super) buttons: UiPointerButtons,
    /// Wheel or trackpad movement this frame.
    pub(super) scroll: [f32; 2],
}

impl PointerFrame {
    /// The state of a window that has reported no pointer at all: a mouse that
    /// has never moved, holding nothing.
    fn none_reported() -> Self {
        Self {
            pointer: ui_pointer_id(WindowPointerId::MOUSE),
            pointer_type: UiPointerType::Mouse,
            pressure: UiUnitScalar::ZERO,
            position: [0.0, 0.0],
            delta: [0.0, 0.0],
            any_held: false,
            down: None,
            up: None,
            buttons: UiPointerButtons::EMPTY,
            scroll: [0.0, 0.0],
        }
    }
}

/// Everything one frame's keyboard contributes to routing.
pub(super) struct KeyboardFrame {
    /// Modifier keys held this frame.
    pub(super) modifiers: UiActionModifiers,
    /// Text committed this frame.
    pub(super) text_events: Vec<TextInputEvent>,
    /// Uncommitted composition state.
    pub(super) composition: TextComposition,
    /// Editing keys held this frame.
    pub(super) edit_keys: TextEditKeys,
    /// Clipboard exchange asked for this frame.
    pub(super) clipboard: Option<ClipboardIntent>,
    /// Step through the edit history asked for this frame.
    pub(super) history: Option<HistoryStep>,
    /// Slider step requested this frame.
    pub(super) slider_step: Option<StepOp>,
    /// Where the keys asked focus to move this frame.
    pub(super) navigation: Option<UiFocusDirection>,
    /// The keys that went down this frame, by the name the device gives them,
    /// with the modifiers left out. A chord is modifiers plus one of these.
    pub(super) chords: Vec<String>,
}

/// This frame's pointers on one window, and which of them a single-pointer
/// route follows.
pub(super) struct PointerFrames {
    /// Every pointer the window reported, plus the state of a window that
    /// reported nothing when it has no pointer to follow.
    all: Vec<PointerFrame>,
    /// Index into `all` of the pointer a single-pointer route follows.
    primary: usize,
}

impl PointerFrames {
    /// The pointer a single-pointer route follows.
    pub(super) fn primary(&self) -> PointerFrame {
        self.all[self.primary]
    }

    /// Every pointer the window reported this frame.
    pub(super) fn all(&self) -> &[PointerFrame] {
        &self.all
    }

    /// Where the primary pointer sits in `all`, so a per-pointer result read
    /// from the same order names the pointer the single-pointer route follows.
    pub(super) fn primary_index(&self) -> usize {
        self.primary
    }
}

/// One canvas's view of a routed frame: where every pointer is, what it is
/// over, and the envelope an action published from it carries.
///
/// Drag routing and gesture recognition both decide what a pointer's travel
/// means, and both decide it against the same facts, so they read the same
/// view rather than each rebuilding one.
pub(super) struct RoutedFrame<'a> {
    pub(super) canvas: acacia_core::Entity,
    pub(super) window: WindowId,
    pub(super) modifiers: UiActionModifiers,
    /// Every pointer the window reported this frame.
    pub(super) pointers: &'a [PointerFrame],
    /// The element each pointer is over, in `pointers` order, or `None` where
    /// the pointer is off this canvas.
    pub(super) targets: &'a [Option<u32>],
}

impl RoutedFrame<'_> {
    /// This frame's facts for `pointer`, while the window still reports it.
    pub(super) fn pointer(&self, pointer: UiPointerId) -> Option<PointerFrame> {
        self.pointers
            .iter()
            .find(|frame| frame.pointer == pointer)
            .copied()
    }

    /// Whether `pointer` is still held down.
    pub(super) fn is_held(&self, pointer: UiPointerId) -> bool {
        self.pointer(pointer).is_some_and(|frame| frame.any_held)
    }

    /// The element `pointer` is over this frame.
    pub(super) fn target(&self, pointer: UiPointerId) -> Option<u32> {
        let index = self
            .pointers
            .iter()
            .position(|frame| frame.pointer == pointer)?;
        self.targets[index]
    }
}

/// Read this frame's pointer facts for `window`, or `None` when the platform
/// has reported no input for it.
///
/// A window nothing has been reported for has no pointer on it at all, which
/// is not the same as a pointer resting at its origin -- an origin is a place
/// a canvas can be hit. So it routes nothing rather than routing a phantom.
///
/// The window may hold several pointers at once, and gesture recognition reads
/// the whole set. The single-pointer route follows the primary one -- the
/// cursor when the platform has a cursor, otherwise the lowest-numbered live
/// contact -- and every action it publishes carries that pointer's own
/// identity, kind and pressure. A contact is never reported as the mouse.
pub(super) fn read_pointer_frames(
    world: &acacia_ecs::World,
    window: acacia_window::WindowId,
    scale: f32,
) -> Option<PointerFrames> {
    let frames = world.get_resource::<WindowInputFrames>()?;
    let mut all: Vec<PointerFrame> = frames
        .get(window)?
        .pointers()
        .map(|pointer| pointer_frame(pointer, scale))
        .collect();
    // A window with nothing to follow routes as a mouse that has never moved,
    // holding nothing, rather than following a contact that has already lifted.
    let primary = primary_pointer(&all).unwrap_or_else(|| {
        all.push(PointerFrame::none_reported());
        all.len() - 1
    });
    Some(PointerFrames { all, primary })
}

/// The pointer a single-pointer route follows: the mouse cursor when the window
/// has one, otherwise the lowest-numbered contact that is touching or moved
/// this frame.
fn primary_pointer(pointers: &[PointerFrame]) -> Option<usize> {
    let mut live: Option<usize> = None;
    for (index, pointer) in pointers.iter().enumerate() {
        if pointer.pointer_type == UiPointerType::Mouse {
            return Some(index);
        }
        let active = pointer.any_held || pointer.delta != [0.0, 0.0];
        if active && live.is_none_or(|current| pointer.pointer < pointers[current].pointer) {
            live = Some(index);
        }
    }
    live
}

/// One window pointer in the shape routing consumes.
fn pointer_frame(pointer: &WindowPointer, scale: f32) -> PointerFrame {
    let position = pointer.position();
    let delta = pointer.delta();
    let mut buttons = UiPointerButtons::EMPTY;
    for held in pointer.buttons().iter() {
        if let Some(bit) = pointer_button_bit(semantic_button(held)) {
            buttons = buttons.with(bit);
        }
    }
    let edge = |pressed: bool| {
        pointer
            .transitions()
            .iter()
            .filter(|edge| edge.pressed == pressed)
            .find_map(|edge| match semantic_button(edge.button) {
                UiPointerButton::None => None,
                button => Some(button),
            })
    };
    PointerFrame {
        pointer: ui_pointer_id(pointer.id()),
        pointer_type: match pointer.kind() {
            WindowPointerKind::Mouse => UiPointerType::Mouse,
            WindowPointerKind::Touch => UiPointerType::Touch,
            WindowPointerKind::Pen => UiPointerType::Pen,
        },
        pressure: UiUnitScalar::new(pointer.pressure()).unwrap_or(UiUnitScalar::ZERO),
        position: [position[0] / scale, position[1] / scale],
        delta: [delta[0] / scale, delta[1] / scale],
        any_held: !pointer.buttons().is_empty(),
        down: edge(true),
        up: edge(false),
        buttons,
        scroll: pointer.wheel(),
    }
}

/// The public identity of one window pointer. Identity zero is the ABI's "no
/// pointer", so window pointers number from one and the mouse is pointer one.
fn ui_pointer_id(pointer: WindowPointerId) -> UiPointerId {
    UiPointerId::new(pointer.0.saturating_add(1))
}

/// The semantic button one platform button names. A button the platform could
/// not name has no semantic button.
fn semantic_button(button: WindowMouseButton) -> UiPointerButton {
    match button {
        WindowMouseButton::Left => UiPointerButton::Primary,
        WindowMouseButton::Right => UiPointerButton::Secondary,
        WindowMouseButton::Middle => UiPointerButton::Auxiliary,
        WindowMouseButton::Other => UiPointerButton::None,
    }
}

/// Whether `window` is the one the platform is delivering keystrokes to.
///
/// Keyboard facts are application-wide: [`read_keyboard_frame`] reads one
/// gameplay input state, not one per window. What says which UI those keys
/// belong to is the window each retained input frame was reported for, so
/// routing asks the frame rather than the keyboard. A window that has reported
/// no frame at all has never been told it lost focus either, which is every
/// headless world with one window and nothing to arbitrate.
pub(super) fn window_holds_keyboard_focus(
    world: &acacia_ecs::World,
    window: acacia_window::WindowId,
) -> bool {
    world
        .get_resource::<WindowInputFrames>()
        .and_then(|frames| frames.get(window).map(|frame| frame.focused()))
        .unwrap_or(true)
}

/// Read this frame's keyboard facts, or `None` when the world routes no
/// gameplay input.
/// The keys a chord names as modifiers rather than as the key itself.
const CHORD_MODIFIERS: [&str; 6] = [
    "LeftShift",
    "RightShift",
    "LeftCtrl",
    "RightCtrl",
    "LeftAlt",
    "RightAlt",
];

pub(super) fn read_keyboard_frame(world: &acacia_ecs::World) -> Option<KeyboardFrame> {
    let input = world.get_resource::<acacia_input::InputResource>()?;
    let key_down = |path: &str| {
        input
            .interner
            .lookup(path)
            .map(|id| {
                input
                    .raw_state
                    .keyboard
                    .is_down(acacia_input::ControlId(id))
            })
            .unwrap_or(false)
    };
    // A modifier is a state, not an edge: shift is still shift on the frame the
    // key it modifies fires, which is never the frame shift itself went down.
    let key_held = |path: &str| {
        input
            .interner
            .lookup(path)
            .map(|id| {
                input
                    .raw_state
                    .keyboard
                    .is_held(acacia_input::ControlId(id))
            })
            .unwrap_or(false)
    };
    let either = |left: &str, right: &str| key_held(left) || key_held(right);
    // Control is the one accelerator this build has: it carries copy, cut and
    // paste, and it is also what turns navigation into word navigation.
    let accelerator = either("Keyboard/LeftCtrl", "Keyboard/RightCtrl");
    let mut modifiers = UiActionModifiers::EMPTY;
    if either("Keyboard/LeftShift", "Keyboard/RightShift") {
        modifiers = modifiers.with(UiActionModifiers::SHIFT);
    }
    if either("Keyboard/LeftCtrl", "Keyboard/RightCtrl") {
        modifiers = modifiers.with(UiActionModifiers::CONTROL);
    }
    if either("Keyboard/LeftAlt", "Keyboard/RightAlt") {
        modifiers = modifiers.with(UiActionModifiers::ALT);
    }
    let keyboard = KeyboardFrame {
        modifiers,
        // Native text-editing facts, reused from the shared keyboard
        // routing: committed printable text plus the edit keys that fired
        // this frame.
        text_events: input.raw_state.keyboard.text_events_this_frame().to_vec(),
        composition: input.raw_state.keyboard.composition().clone(),
        edit_keys: TextEditKeys {
            backspace: key_down("Keyboard/Backspace"),
            delete: key_down("Keyboard/Delete"),
            left: key_down("Keyboard/ArrowLeft"),
            right: key_down("Keyboard/ArrowRight"),
            up: key_down("Keyboard/ArrowUp"),
            down: key_down("Keyboard/ArrowDown"),
            home: key_down("Keyboard/Home"),
            end: key_down("Keyboard/End"),
            // Held shift turns navigation into selection rather than firing an
            // edit of its own.
            extend: key_held("Keyboard/LeftShift") || key_held("Keyboard/RightShift"),
            word: accelerator,
        },
        clipboard: match () {
            _ if !accelerator => None,
            _ if key_down("Keyboard/C") => Some(ClipboardIntent::Copy),
            _ if key_down("Keyboard/X") => Some(ClipboardIntent::Cut),
            _ if key_down("Keyboard/V") => Some(ClipboardIntent::Paste),
            _ => None,
        },
        // Shifted Z and Y both step forward, because both are what people who
        // learned this on different platforms reach for.
        history: match () {
            _ if !accelerator => None,
            _ if key_down("Keyboard/Y") => Some(HistoryStep::Forward),
            _ if !key_down("Keyboard/Z") => None,
            _ if key_held("Keyboard/LeftShift") || key_held("Keyboard/RightShift") => {
                Some(HistoryStep::Forward)
            }
            _ => Some(HistoryStep::Back),
        },
        // Slider stepping shares the arrow/home/end keys with text editing;
        // they route by focused control kind, so at most one consumer acts per
        // frame.
        slider_step: if key_down("Keyboard/ArrowUp") || key_down("Keyboard/ArrowRight") {
            Some(StepOp::Increment)
        } else if key_down("Keyboard/ArrowDown") || key_down("Keyboard/ArrowLeft") {
            Some(StepOp::Decrement)
        } else if key_down("Keyboard/PageUp") {
            Some(StepOp::PageIncrement)
        } else if key_down("Keyboard/PageDown") {
            Some(StepOp::PageDecrement)
        } else if key_down("Keyboard/Home") {
            Some(StepOp::Home)
        } else if key_down("Keyboard/End") {
            Some(StepOp::End)
        } else {
            None
        },
        // Tab is nobody else's key, so it always asks focus to move. The
        // arrows are shared with text editing and slider stepping, so they ask
        // here and the router decides -- at most one consumer acts per frame.
        navigation: if key_down("Keyboard/Tab") {
            Some(
                if key_held("Keyboard/LeftShift") || key_held("Keyboard/RightShift") {
                    UiFocusDirection::Previous
                } else {
                    UiFocusDirection::Next
                },
            )
        } else if key_down("Keyboard/ArrowLeft") {
            Some(UiFocusDirection::Left)
        } else if key_down("Keyboard/ArrowRight") {
            Some(UiFocusDirection::Right)
        } else if key_down("Keyboard/ArrowUp") {
            Some(UiFocusDirection::Up)
        } else if key_down("Keyboard/ArrowDown") {
            Some(UiFocusDirection::Down)
        } else {
            None
        },
        chords: chord_keys(&input),
    };
    Some(keyboard)
}

/// The name of every key that went down this frame, apart from the modifiers a
/// chord names separately.
///
/// A key nothing has interned is a key nothing can be bound to, so the frame
/// reports what the device actually named rather than a fixed vocabulary: an
/// authored chord is matched against this, and a chord naming something no
/// device reports simply never matches.
fn chord_keys(input: &acacia_input::InputResource) -> Vec<String> {
    let mut keys: Vec<String> = input
        .raw_state
        .keyboard
        .down_this_frame
        .iter()
        .filter_map(|id| input.interner.resolve(id.0))
        .filter_map(|path| path.strip_prefix("Keyboard/"))
        .filter(|name| !CHORD_MODIFIERS.contains(name))
        .map(str::to_owned)
        .collect();
    // A set has no order of its own, and what a frame reports must not depend
    // on one.
    keys.sort_unstable();
    keys
}

/// The held-buttons bit one semantic button occupies. `None` has no bit.
fn pointer_button_bit(button: UiPointerButton) -> Option<UiPointerButtons> {
    match button {
        UiPointerButton::None => None,
        UiPointerButton::Primary => Some(UiPointerButtons::PRIMARY),
        UiPointerButton::Secondary => Some(UiPointerButtons::SECONDARY),
        UiPointerButton::Auxiliary => Some(UiPointerButtons::AUXILIARY),
        UiPointerButton::Back => Some(UiPointerButtons::BACK),
        UiPointerButton::Forward => Some(UiPointerButtons::FORWARD),
    }
}

/// Which canvases each window holds, in the order routing visits them.
///
/// `sort_order` ascending is the order a window draws its canvases in, and
/// canvases stating the same order are drawn in the order they were mounted.
/// Reversing both is the order the pointer meets them in: topmost first, so
/// the canvas drawn over another answers for the window before it does.
pub(super) fn routing_order(world: &World) -> Vec<(WindowId, Vec<acacia_core::Entity>)> {
    let Some(store) = world.get_resource::<UiDocumentStore>() else {
        return Vec::new();
    };
    let mut windows: BTreeMap<WindowId, Vec<(i32, acacia_core::Entity)>> = BTreeMap::new();
    for (&entity, state) in store.iter() {
        windows
            .entry(state.target_window)
            .or_default()
            .push((state.sort_order, entity));
    }
    drop(store);
    windows
        .into_iter()
        .map(|(window, mut canvases)| {
            canvases.sort_by(|left, right| right.cmp(left));
            let order = canvases.into_iter().map(|(_, entity)| entity).collect();
            (window, order)
        })
        .collect()
}
