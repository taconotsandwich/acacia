//! What a direct pointer's travel means.
//!
//! A mouse click is one press and one release on the same element, so routing
//! publishes it straight from the pointer stream. A finger is not so simple:
//! the same contact may turn out to be a tap, the start of a pan, or one half
//! of a pinch, and which one it is only becomes clear as it travels. This
//! module holds that decision. It follows every contact the window reports,
//! keeps the little state the decision needs between frames, and publishes the
//! tap, pan and pinch actions the action ABI already describes.
//!
//! Two rules keep the decision honest. A contact only drives a gesture the
//! authored `touch-action` permits -- intersected up the ancestor chain, so an
//! element cannot re-permit what an ancestor forbade. And a contact commits to
//! one role: once it pans it can no longer tap, and a pinch forming out of two
//! contacts cancels the pan one of them had already started.

use acacia_ui_api::{
    UiActionPayloadData, UiActionPinch, UiPointerButton, UiPointerButtons, UiPointerFacts,
    UiPointerId, UiPointerType,
};
use acacia_ui_style::TouchActionPermissions;

use super::frame::RoutedFrame;
use super::publish::{invoke_pointer as invoke, pointer_facts};
use super::*;

/// How far a contact may travel and still be a tap, in logical window units.
const TAP_SLOP: f32 = 8.0;
/// How far a contact must travel before it is panning rather than resting.
const PAN_SLOP: f32 = 8.0;
/// How far two contacts' separation must change before they are pinching.
const PINCH_SLOP: f32 = 8.0;
/// How far the line between two contacts must turn before they are pinching,
/// in radians (five degrees).
const PINCH_ROTATION_SLOP: f32 = 0.087;

/// What one contact has committed to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ContactRole {
    /// Still open: it may yet tap, pan or pinch.
    #[default]
    Undecided,
    /// Driving the pan on the element it landed on.
    Panning,
    /// One half of the pinch.
    Pinching,
    /// It drove a gesture, so its release is not a tap.
    Spent,
}

/// One direct pointer gesture recognition is following.
#[derive(Clone, Copy)]
struct Contact {
    pointer: UiPointerId,
    kind: UiPointerType,
    /// Element the contact landed on.
    node: u32,
    /// Where it landed, in logical window units.
    origin: [f32; 2],
    disclosure: bool,
    /// Where it is now, in logical window units.
    position: [f32; 2],
    /// What the element it landed on, and every ancestor above it, permit.
    permissions: TouchActionPermissions,
    role: ContactRole,
}

impl Contact {
    /// How far the contact has travelled since it landed.
    fn travel(self) -> [f32; 2] {
        [
            self.position[0] - self.origin[0],
            self.position[1] - self.origin[1],
        ]
    }

    /// The travel a permitted axis may see. An axis the element forbids reads
    /// as no movement at all, so a contact that only moves along a forbidden
    /// axis never starts a pan.
    fn permitted(self, movement: [f32; 2]) -> [f32; 2] {
        [
            if self.permissions.pan_x() {
                movement[0]
            } else {
                0.0
            },
            if self.permissions.pan_y() {
                movement[1]
            } else {
                0.0
            },
        ]
    }

    /// The facts an action reports when the contact itself is not moving: a
    /// gesture that starts, ends or is cancelled reports where the contact is,
    /// holding nothing.
    fn resting_facts(self, button: UiPointerButton) -> UiPointerFacts {
        UiPointerFacts {
            pointer: self.pointer,
            pointer_type: self.kind,
            button,
            buttons: UiPointerButtons::EMPTY,
            window_x: self.position[0],
            window_y: self.position[1],
            delta_x: 0.0,
            delta_y: 0.0,
            pressure: acacia_ui_api::UiUnitScalar::ZERO,
        }
    }
}

/// The pan one contact is driving.
#[derive(Clone, Copy)]
struct Pan {
    pointer: UiPointerId,
    /// Element the pan is addressed to.
    node: u32,
}

/// The pinch two contacts are driving.
#[derive(Clone, Copy)]
struct Pinch {
    pointers: [UiPointerId; 2],
    /// Element the pinch is addressed to: the nearest one containing both
    /// contacts, so a gesture spanning two children is reported to the parent
    /// that holds them.
    node: u32,
    /// Separation of the contacts when the pinch was recognized. The published
    /// scale is relative to it, so a pinch starts at exactly one.
    start_distance: f32,
    /// Angle of the line between the contacts when the pinch was recognized.
    start_angle: f32,
    /// Whether the pair has passed its slop and been published as a pinch.
    active: bool,
    /// Last pinch reported, so an end reports where the gesture left off even
    /// when the window has already dropped a contact.
    reported: UiActionPinch,
}

/// Everything gesture recognition remembers between frames on one canvas.
#[derive(Default)]
pub(crate) struct GestureState {
    contacts: Vec<Contact>,
    pan: Option<Pan>,
    pinch: Option<Pinch>,
}

impl GestureState {
    pub(crate) fn forget_nodes(&mut self, removed: impl Fn(u32) -> bool) {
        self.contacts.retain(|contact| !removed(contact.node));
        if self.pan.is_some_and(|pan| removed(pan.node)) {
            self.pan = None;
        }
        if self.pinch.is_some_and(|pinch| {
            removed(pinch.node)
                || pinch
                    .pointers
                    .iter()
                    .any(|pointer| self.contact(*pointer).is_none())
        }) {
            self.pinch = None;
        }
    }

    /// The contact `pointer` is driving, while it is still down.
    fn contact(&self, pointer: UiPointerId) -> Option<Contact> {
        self.contacts
            .iter()
            .find(|held| held.pointer == pointer)
            .copied()
    }

    /// Commit `pointer` to `role`.
    fn commit(&mut self, pointer: UiPointerId, role: ContactRole) {
        if let Some(contact) = self
            .contacts
            .iter_mut()
            .find(|contact| contact.pointer == pointer)
        {
            contact.role = role;
        }
    }
}

/// Give up the pointer a drag has claimed: it no longer taps, pans or pinches.
///
/// A drag and a gesture are two readings of the same travel, and the drag's
/// threshold is the shorter one, so the drag decides first and the contact is
/// spent by the time gesture recognition looks at it.
pub(super) fn release_to_drag(state: &mut MountedUiInstance, pointer: UiPointerId) {
    state.gestures.commit(pointer, ContactRole::Spent);
}

/// Cancel the gestures a window can no longer deliver input for.
pub(super) fn cancel(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    frame: &RoutedFrame<'_>,
) {
    let mut gestures = std::mem::take(&mut state.gestures);
    finish_pinch(
        state,
        stream.as_deref_mut(),
        frame,
        &mut gestures,
        UiActionKind::PinchCancel,
    );
    finish_pan(state, stream, frame, &mut gestures, UiActionKind::PanCancel);
}

/// Recognize this frame's gestures on one canvas, publishing what they mean.
///
/// The pan's element and the pixels it travelled come back, because a pan over
/// a box that scrolls is what scrolls it, and scrolling writes the state this
/// pass is holding.
pub(super) fn recognize(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    frame: &RoutedFrame<'_>,
) -> Option<(u32, [f32; 2])> {
    // The pass reads the tree that owns the state while it writes the state, so
    // the state moves out for the pass and back at the end.
    let mut gestures = std::mem::take(&mut state.gestures);
    open_contacts(state, frame, &mut gestures);
    for contact in &mut gestures.contacts {
        if let Some(pointer) = frame.pointer(contact.pointer) {
            contact.position = pointer.position;
        }
    }
    update_pinch(state, stream.as_deref_mut(), frame, &mut gestures);
    let panned = update_pan(state, stream.as_deref_mut(), frame, &mut gestures);
    close_contacts(state, stream, frame, &mut gestures);
    state.gestures = gestures;
    panned
}

/// Start following every direct pointer that landed on the canvas this frame.
/// An indirect pointer -- the mouse -- clicks and drags instead, so it is never
/// followed here.
fn open_contacts(state: &MountedUiInstance, frame: &RoutedFrame<'_>, gestures: &mut GestureState) {
    for pointer in frame.pointers {
        if pointer.pointer_type == UiPointerType::Mouse || pointer.down.is_none() {
            continue;
        }
        let Some(node) = frame
            .target(pointer.pointer)
            .filter(|&node| node_accepts_input(state, node))
        else {
            continue;
        };
        gestures
            .contacts
            .retain(|contact| contact.pointer != pointer.pointer);
        gestures.contacts.push(Contact {
            disclosure: frame
                .position(pointer.pointer)
                .and_then(|point| super::tree::disclosure(state, node, point))
                .is_some(),
            pointer: pointer.pointer,
            kind: pointer.pointer_type,
            node,
            origin: pointer.position,
            position: pointer.position,
            permissions: resolve_touch_action(state.view(), node),
            role: ContactRole::Undecided,
        });
    }
}

/// Advance the pinch: pair two contacts, recognize the gesture, report it, or
/// end it.
fn update_pinch(
    state: &MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    frame: &RoutedFrame<'_>,
    gestures: &mut GestureState,
) {
    let Some(pinch) = gestures.pinch else {
        form_pinch(state, gestures);
        return;
    };
    let held = pinch
        .pointers
        .map(|pointer| gestures.contact(pointer).filter(|_| frame.is_held(pointer)));
    let [Some(first), Some(second)] = held else {
        let kind = if node_accepts_input(state, pinch.node) {
            UiActionKind::PinchEnd
        } else {
            UiActionKind::PinchCancel
        };
        finish_pinch(state, stream, frame, gestures, kind);
        return;
    };
    if !node_accepts_input(state, pinch.node) {
        finish_pinch(state, stream, frame, gestures, UiActionKind::PinchCancel);
        return;
    }
    let (distance, angle, center) = pair_geometry(first, second);
    if !pinch.active {
        if (distance - pinch.start_distance).abs() <= PINCH_SLOP
            && (angle - pinch.start_angle).abs() <= PINCH_ROTATION_SLOP
        {
            return;
        }
        // Rebase on the geometry at recognition, so the pinch opens reporting
        // no change and every later report is relative to where it began.
        let reported = UiActionPinch::identity(center[0], center[1]);
        gestures.pinch = Some(Pinch {
            start_distance: distance.max(f32::MIN_POSITIVE),
            start_angle: angle,
            active: true,
            reported,
            ..pinch
        });
        // The pair drives a pinch now, so neither contact still taps, and a pan
        // one of them had started is no longer theirs to drive.
        for pointer in pinch.pointers {
            gestures.commit(pointer, ContactRole::Pinching);
        }
        if gestures
            .pan
            .is_some_and(|pan| pinch.pointers.contains(&pan.pointer))
        {
            finish_pan(
                state,
                stream.as_deref_mut(),
                frame,
                gestures,
                UiActionKind::PanCancel,
            );
        }
        publish(
            stream,
            frame,
            state,
            pinch.node,
            UiActionKind::PinchStart,
            UiActionPayloadData::Pinch(reported),
        );
        return;
    }
    let reported = UiActionPinch {
        center_x: center[0],
        center_y: center[1],
        scale: (distance / pinch.start_distance).max(f32::MIN_POSITIVE),
        rotation_radians: angle - pinch.start_angle,
    };
    if reported == pinch.reported {
        return;
    }
    gestures.pinch = Some(Pinch { reported, ..pinch });
    publish(
        stream,
        frame,
        state,
        pinch.node,
        UiActionKind::Pinch,
        UiActionPayloadData::Pinch(reported),
    );
}

/// Pair up two contacts that both permit pinching, taking their separation as
/// the baseline the gesture is measured against. Three contacts say nothing
/// about which two are pinching, so no pair forms until one lifts.
fn form_pinch(state: &MountedUiInstance, gestures: &mut GestureState) {
    let mut open = gestures
        .contacts
        .iter()
        .filter(|contact| contact.permissions.pinch() && contact.role != ContactRole::Spent)
        .copied();
    let (Some(first), Some(second), None) = (open.next(), open.next(), open.next()) else {
        return;
    };
    let node = common_ancestor(state.view(), first.node, second.node);
    if !node_accepts_input(state, node) {
        return;
    }
    let (distance, angle, center) = pair_geometry(first, second);
    gestures.pinch = Some(Pinch {
        pointers: [first.pointer, second.pointer],
        node,
        start_distance: distance.max(f32::MIN_POSITIVE),
        start_angle: angle,
        active: false,
        reported: UiActionPinch::identity(center[0], center[1]),
    });
}

/// Stop following the pinch, reporting where it left off. A pair that never
/// passed its slop was never published, so it ends silently.
fn finish_pinch(
    state: &MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    frame: &RoutedFrame<'_>,
    gestures: &mut GestureState,
    kind: UiActionKind,
) {
    let Some(pinch) = gestures.pinch.take() else {
        return;
    };
    for pointer in pinch.pointers {
        gestures.commit(pointer, ContactRole::Spent);
    }
    if pinch.active {
        publish(
            stream,
            frame,
            state,
            pinch.node,
            kind,
            UiActionPayloadData::Pinch(pinch.reported),
        );
    }
}

/// Advance the pan: recognize one, report its movement, or end it.
///
/// A pan that moved reports its element and the pixels it travelled, so the
/// caller can scroll the box the movement belongs to.
fn update_pan(
    state: &MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    frame: &RoutedFrame<'_>,
    gestures: &mut GestureState,
) -> Option<(u32, [f32; 2])> {
    let Some(pan) = gestures.pan else {
        start_pan(state, stream, frame, gestures);
        return None;
    };
    if !node_accepts_input(state, pan.node) {
        finish_pan(state, stream, frame, gestures, UiActionKind::PanCancel);
        return None;
    }
    let held = gestures
        .contact(pan.pointer)
        .filter(|_| frame.is_held(pan.pointer));
    let (Some(contact), Some(pointer)) = (held, frame.pointer(pan.pointer)) else {
        finish_pan(state, stream, frame, gestures, UiActionKind::PanEnd);
        return None;
    };
    let delta = contact.permitted(pointer.delta);
    if delta == [0.0, 0.0] {
        return None;
    }
    publish(
        stream,
        frame,
        state,
        pan.node,
        UiActionKind::Pan,
        UiActionPayloadData::Pan(pointer_facts(&pointer, UiPointerButton::None, delta)),
    );
    Some((pan.node, delta))
}

/// Recognize a pan out of the first contact that has travelled past the slop
/// along an axis its element permits.
fn start_pan(
    state: &MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    frame: &RoutedFrame<'_>,
    gestures: &mut GestureState,
) {
    let Some(contact) = gestures
        .contacts
        .iter()
        .find(|contact| {
            contact.role == ContactRole::Undecided
                && length(contact.permitted(contact.travel())) > PAN_SLOP
                && node_accepts_input(state, contact.node)
        })
        .copied()
    else {
        return;
    };
    gestures.commit(contact.pointer, ContactRole::Panning);
    gestures.pan = Some(Pan {
        pointer: contact.pointer,
        node: contact.node,
    });
    // A pan opens where the contact is; the movement that recognized it is the
    // slop, not something the element should scroll by.
    publish(
        stream,
        frame,
        state,
        contact.node,
        UiActionKind::PanStart,
        UiActionPayloadData::Pan(contact.resting_facts(UiPointerButton::None)),
    );
}

/// Report the pan's last position under `kind` and stop following it.
fn finish_pan(
    state: &MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    frame: &RoutedFrame<'_>,
    gestures: &mut GestureState,
    kind: UiActionKind,
) {
    let Some(pan) = gestures.pan.take() else {
        return;
    };
    gestures.commit(pan.pointer, ContactRole::Spent);
    let Some(contact) = gestures.contact(pan.pointer) else {
        return;
    };
    publish(
        stream,
        frame,
        state,
        pan.node,
        kind,
        UiActionPayloadData::Pan(contact.resting_facts(UiPointerButton::None)),
    );
}

/// Stop following the contacts the window no longer reports, publishing a tap
/// for each one that lifted where it landed without driving anything else.
fn close_contacts(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    frame: &RoutedFrame<'_>,
    gestures: &mut GestureState,
) {
    let mut lifted: Vec<Contact> = Vec::new();
    gestures.contacts.retain(|contact| {
        let held = frame.is_held(contact.pointer);
        if !held {
            lifted.push(*contact);
        }
        held
    });
    for contact in lifted {
        if contact.role != ContactRole::Undecided
            || length(contact.travel()) > TAP_SLOP
            || frame.target(contact.pointer) != Some(contact.node)
            || !node_accepts_input(state, contact.node)
        {
            continue;
        }
        push_ui_action(
            stream.as_deref_mut(),
            frame.canvas,
            UiActionSource::new(state, contact.node),
            frame.window,
            UiActionKind::Tap,
            frame.modifiers,
            UiActionPayloadData::Pointer(contact.resting_facts(UiPointerButton::Primary)),
        );
        // A tap completes the activation a click completes: one path, so a
        // finger and a mouse drive an authored command and a native toggle
        // exactly alike.
        invoke(
            state,
            stream.as_deref_mut(),
            frame.canvas,
            frame.window,
            frame.modifiers,
            contact.node,
            frame.position(contact.pointer),
            contact.disclosure,
        );
    }
}

/// Publish one gesture action addressed to `node`.
fn publish(
    stream: Option<&mut UiActionStream>,
    frame: &RoutedFrame<'_>,
    state: &MountedUiInstance,
    node: u32,
    kind: UiActionKind,
    payload: UiActionPayloadData,
) {
    push_ui_action(
        stream,
        frame.canvas,
        UiActionSource::new(state, node),
        frame.window,
        kind,
        frame.modifiers,
        payload,
    );
}

/// The separation, angle and midpoint of two contacts.
fn pair_geometry(first: Contact, second: Contact) -> (f32, f32, [f32; 2]) {
    let span = [
        second.position[0] - first.position[0],
        second.position[1] - first.position[1],
    ];
    let center = [
        (first.position[0] + second.position[0]) * 0.5,
        (first.position[1] + second.position[1]) * 0.5,
    ];
    (length(span), span[1].atan2(span[0]), center)
}

/// The length of a two-dimensional span.
fn length(span: [f32; 2]) -> f32 {
    span[0].hypot(span[1])
}

/// What `node` and every ancestor above it permit a contact to drive.
/// `touch-action` does not inherit: an element states what it permits, and the
/// used policy is the intersection up the chain, so a child may narrow what an
/// ancestor allowed but never widen it.
fn resolve_touch_action(view: MountedDom<'_>, node: u32) -> TouchActionPermissions {
    let mut permissions = TouchActionPermissions::ALL;
    let mut current = Some(node);
    while let Some(index) = current {
        permissions = permissions.intersect(view.style(index).touch_action.permissions());
        current = view.parent(index);
    }
    permissions
}

/// The nearest element containing both `first` and `second`.
fn common_ancestor(view: MountedDom<'_>, first: u32, second: u32) -> u32 {
    let mut chain = Vec::new();
    let mut current = Some(first);
    while let Some(index) = current {
        chain.push(index);
        current = view.parent(index);
    }
    let mut current = Some(second);
    while let Some(index) = current {
        if chain.contains(&index) {
            return index;
        }
        current = view.parent(index);
    }
    view.root()
}
