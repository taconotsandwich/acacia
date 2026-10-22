//! This frame's raw input, read once and in the shape UI routing consumes.
//!
//! Pointer facts come from the window they happened on: `acacia-window` retains
//! one snapshot per window, and routing reads the pointer identities, kinds,
//! positions, buttons and pressures it holds. Coordinates are logical window
//! units -- the physical position divided by that window's display scale.
//! Keyboard and text facts come from the same per-window frame. Gameplay may
//! adapt its own window into logical actions without becoming a second source
//! of UI keyboard or composition state.
//!
//! Which canvases a window holds, and the order the pointer meets them in, is
//! read here too: it is a fact about this frame's world rather than a decision
//! routing makes.

use std::collections::BTreeMap;

use acacia_ui_api::{
    UiActionModifiers, UiFocusDirection, UiPointerButton, UiPointerButtons, UiPointerId,
    UiPointerType, UiUnitScalar,
};
use acacia_window::{
    WindowComposition, WindowInputFrames, WindowMouseButton, WindowPointer, WindowPointerId,
    WindowPointerKind, WindowPointerSample, WindowTextEvent,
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
    /// Whether the pointer is over nothing: it has left the window, or the
    /// window has reported no pointer at all.
    pub(super) away: bool,
}

impl PointerFrame {
    /// The state of a window that has reported no pointer at all: a mouse that
    /// has never moved, holding nothing and over nothing.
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
            away: true,
        }
    }
}

/// A key-down edge and the modifiers held when it arrived.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct KeyPress {
    pub(super) key: String,
    pub(super) modifiers: UiActionModifiers,
}

/// Everything one keyboard step contributes to routing: at most one key that
/// went down, and the text that arrived before it.
pub(super) struct KeyboardFrame {
    /// The step comes after the frame's pointer-button edges numbered below
    /// this, and before the rest.
    pub(super) pointer_sequence: usize,
    /// Modifier keys held when the key went down.
    pub(super) modifiers: UiActionModifiers,
    /// Whether the platform editing shortcut selected the entire value.
    pub(super) select_all: bool,
    /// Text committed before the key.
    pub(super) text_events: Vec<WindowTextEvent>,
    /// Uncommitted composition state.
    pub(super) composition: WindowComposition,
    /// The editing key pressed.
    pub(super) edit_keys: TextEditKeys,
    /// Clipboard exchange asked for.
    pub(super) clipboard: Option<ClipboardIntent>,
    /// Step through the edit history asked for.
    pub(super) history: Option<HistoryStep>,
    /// Slider step requested.
    pub(super) slider_step: Option<StepOp>,
    /// Where the key asked focus to move.
    pub(super) navigation: Option<UiFocusDirection>,
    /// The key that went down, by the name the device gives it, with the
    /// modifiers held at its press, unless it is a modifier. A chord is
    /// modifiers plus this key.
    pub(super) chords: Vec<KeyPress>,
}

/// This frame's pointers on one window, and which of them a single-pointer
/// route follows.
pub(super) struct PointerFrames {
    /// Every pointer the window reported, plus the state of a window that
    /// reported nothing when it has no pointer to follow.
    all: Vec<PointerFrame>,
    /// Index into `all` of the pointer a single-pointer route follows.
    primary: usize,
    /// The wheel reports the primary pointer sent this frame, in arrival
    /// order. Only the frame's last step carries them.
    wheels: Vec<scroll::wheel::WheelTurn>,
    /// The `sequence` of the button edge this step routes, or of the release
    /// whose travel it routes. The frame's last step routes none.
    edge: Option<usize>,
}

impl PointerFrames {
    fn new(mut all: Vec<PointerFrame>) -> Self {
        let primary = primary_pointer(&all).unwrap_or_else(|| {
            all.push(PointerFrame::none_reported());
            all.len() - 1
        });
        Self {
            all,
            primary,
            wheels: Vec::new(),
            edge: None,
        }
    }

    pub(super) fn edge(&self) -> Option<usize> {
        self.edge
    }

    /// The wheel reports the primary pointer sent this frame, in arrival
    /// order, each in the logical pixels it carries content.
    pub(super) fn wheels(&self) -> &[scroll::wheel::WheelTurn] {
        &self.wheels
    }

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

    /// The same pointers with nothing happening to them: where they are,
    /// holding what they hold, with no travel, edge or wheel. A key pressed
    /// after the frame's last pointer step routes with this.
    pub(super) fn at_rest(&self) -> Self {
        Self {
            all: self
                .all
                .iter()
                .map(|frame| PointerFrame {
                    delta: [0.0; 2],
                    down: None,
                    up: None,
                    ..*frame
                })
                .collect(),
            primary: self.primary,
            wheels: Vec::new(),
            edge: None,
        }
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
    /// The same pointers in the canvas coordinate space, including world canvases.
    pub(super) positions: &'a [Option<[f32; 2]>],
    /// The element each pointer is over, in `pointers` order, or `None` where
    /// the pointer is off this canvas.
    pub(super) targets: &'a [Option<u32>],
}

impl RoutedFrame<'_> {
    pub(super) fn position(&self, pointer: UiPointerId) -> Option<[f32; 2]> {
        let index = self
            .pointers
            .iter()
            .position(|frame| frame.pointer == pointer)?;
        self.positions.get(index).copied().flatten()
    }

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
///
/// Alongside the steps comes the pointers at rest as the frame began, which a
/// key pressed before the frame's first button edge routes with.
pub(super) fn read_pointer_frames(
    world: &acacia_ecs::World,
    window: acacia_window::WindowId,
    scale: f32,
) -> Option<(PointerFrames, Vec<PointerFrames>)> {
    let frames = world.get_resource::<WindowInputFrames>()?;
    let pointers: Vec<_> = frames.get(window)?.pointers().collect();
    let mut current: Vec<_> = pointers
        .iter()
        .map(|pointer| pointer_frame(pointer, pointer.frame_start(), scale))
        .collect();
    let start = PointerFrames::new(current.clone()).at_rest();
    let mut edges: Vec<_> = pointers
        .iter()
        .enumerate()
        .flat_map(|(index, pointer)| pointer.transitions().iter().map(move |edge| (index, edge)))
        .collect();
    edges.sort_by_key(|(_, edge)| edge.sequence);
    let mut routed = Vec::with_capacity(edges.len() + 1);
    for (index, edge) in edges {
        let button = semantic_button(edge.button);
        let previous = current[index].position;
        let mut frame = pointer_frame(pointers[index], edge.sample, scale);
        frame.delta = [
            frame.position[0] - previous[0],
            frame.position[1] - previous[1],
        ];
        if !edge.pressed && frame.delta != [0.0; 2] {
            // Travel that arrives with a release was made with the button
            // still down. It is routed first as a move of the held pointer, so
            // whatever holds the pointer follows it to where it let go before
            // the release ends the hold.
            current[index] = PointerFrame {
                position: frame.position,
                delta: frame.delta,
                away: frame.away,
                ..current[index]
            };
            routed.push(PointerFrames {
                edge: Some(edge.sequence),
                ..PointerFrames::new(current.clone())
            });
            current[index].delta = [0.0; 2];
            frame.delta = [0.0; 2];
        }
        if button != UiPointerButton::None {
            if edge.pressed {
                frame.down = Some(button);
            } else {
                frame.up = Some(button);
            }
        }
        current[index] = frame;
        routed.push(PointerFrames {
            edge: Some(edge.sequence),
            ..PointerFrames::new(current.clone())
        });
        current[index].delta = [0.0; 2];
        current[index].down = None;
        current[index].up = None;
    }
    // The final step carries remaining travel and wheel movement exactly once.
    // The first key press that came after every pointer edge is routed with
    // it.
    for (frame, pointer) in current.iter_mut().zip(pointers.iter().copied()) {
        let previous = frame.position;
        *frame = pointer_frame(pointer, pointer.sample(), scale);
        frame.delta = [
            frame.position[0] - previous[0],
            frame.position[1] - previous[1],
        ];
    }
    let mut last = PointerFrames::new(current);
    if let Some(pointer) = pointers.get(last.primary) {
        last.wheels = pointer
            .wheels()
            .iter()
            .map(|wheel| scroll::wheel::WheelTurn {
                phase: wheel.phase,
                travel: wheel.travel(scale),
            })
            .collect();
    }
    routed.push(last);
    Some((start, routed))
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
        let active = pointer.any_held
            || pointer.delta != [0.0, 0.0]
            || pointer.down.is_some()
            || pointer.up.is_some();
        if active && live.is_none_or(|current| pointer.pointer < pointers[current].pointer) {
            live = Some(index);
        }
    }
    live
}

/// One window pointer in the shape routing consumes.
fn pointer_frame(pointer: &WindowPointer, sample: WindowPointerSample, scale: f32) -> PointerFrame {
    let position = sample.position;
    let mut buttons = UiPointerButtons::EMPTY;
    for held in sample.buttons.iter() {
        if let Some(bit) = pointer_button_bit(semantic_button(held)) {
            buttons = buttons.with(bit);
        }
    }
    PointerFrame {
        pointer: ui_pointer_id(pointer.id()),
        pointer_type: match pointer.kind() {
            WindowPointerKind::Mouse => UiPointerType::Mouse,
            WindowPointerKind::Touch => UiPointerType::Touch,
            WindowPointerKind::Pen => UiPointerType::Pen,
        },
        pressure: UiUnitScalar::new(sample.pressure).unwrap_or(UiUnitScalar::ZERO),
        position: [position[0] / scale, position[1] / scale],
        delta: [0.0; 2],
        any_held: !sample.buttons.is_empty(),
        down: None,
        up: None,
        buttons,
        away: sample.outside,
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
        WindowMouseButton::Back | WindowMouseButton::Forward | WindowMouseButton::Other => {
            UiPointerButton::None
        }
    }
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
/// the canvas drawn over another answers for the window before it does. A
/// canvas mounted at an element is drawn inside its host, over the element,
/// so it is met just ahead of the host it is drawn in.
pub(super) fn routing_order(world: &World) -> Vec<(WindowId, Vec<acacia_core::Entity>)> {
    let Some(store) = world.get_resource::<UiDocumentStore>() else {
        return Vec::new();
    };
    let mut windows: BTreeMap<WindowId, Vec<(i32, acacia_core::Entity)>> = BTreeMap::new();
    // The placed canvases mounted in each host.
    let mut mounted: BTreeMap<acacia_core::Entity, Vec<acacia_core::Entity>> = BTreeMap::new();
    for (&entity, state) in store.iter() {
        // A mounted canvas holds no part of a window of its own: it is met
        // where its host is, and one with no place is met nowhere.
        match state.mount {
            Some(mount) if mount.placement.is_some() => {
                mounted.entry(mount.target.host).or_default().push(entity);
            }
            Some(_) => {}
            None => windows
                .entry(state.target_window)
                .or_default()
                .push((state.sort_order, entity)),
        }
    }
    drop(store);
    windows
        .into_iter()
        .map(|(window, mut canvases)| {
            canvases.sort_by(|left, right| right.cmp(left));
            let mut order = Vec::new();
            for (_, entity) in canvases {
                push_with_mounted(&mounted, entity, &mut order);
            }
            (window, order)
        })
        .collect()
}

/// Push `canvas` onto `order` just behind the canvases mounted in it, which
/// are drawn over it at its elements.
///
/// Only a canvas a window holds starts a descent, and each canvas has one
/// host, so a chain of mounts that loops is never reached.
fn push_with_mounted(
    mounted: &BTreeMap<acacia_core::Entity, Vec<acacia_core::Entity>>,
    canvas: acacia_core::Entity,
    order: &mut Vec<acacia_core::Entity>,
) {
    for &inner in mounted.get(&canvas).into_iter().flatten().rev() {
        push_with_mounted(mounted, inner, order);
    }
    order.push(canvas);
}
