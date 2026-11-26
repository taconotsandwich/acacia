//! What a mounted instance remembers about the interactions in flight on it.
//!
//! Input reads each frame's pointers and keys and decides what they mean, but
//! a drag, a gesture or a typed field outlives the frame that started it, and
//! the tree that holds it is the mounted instance. The state lives here, beside
//! the instance that stores it; what it means stays with input.

use acacia_ui_api::{
    UiActionPinch, UiElementId, UiPointerButton, UiPointerButtons, UiPointerFacts, UiPointerId,
    UiPointerType,
};
use acacia_ui_style::TouchActionPermissions;
use acacia_ui_text::TextSelection;

/// What one canvas's drag is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum DragState {
    /// Nothing is being carried.
    #[default]
    Resting,
    /// A pointer is down on a drag source and has not yet travelled far enough
    /// to be carrying it.
    Pressed {
        pointer: UiPointerId,
        /// Element the press landed on, or the nearest drag source above it.
        source: u32,
        /// Where the press landed, in logical window units.
        origin: [f32; 2],
    },
    /// A drag is in flight.
    Dragging {
        /// Element the drag started from.
        source: u32,
        /// The compatible drop target under the pointer, when it is over one.
        target: Option<u32>,
        /// Where the pointer was last seen, holding no movement of its own, so
        /// a drag the window stops reporting still cancels where it left off.
        facts: UiPointerFacts,
    },
}

/// What one contact has committed to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ContactRole {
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
pub(crate) struct Contact {
    pub(crate) pointer: UiPointerId,
    pub(crate) kind: UiPointerType,
    /// Element the contact landed on.
    pub(crate) node: u32,
    /// Where it landed, in logical window units.
    pub(crate) origin: [f32; 2],
    pub(crate) disclosure: bool,
    /// Where it is now, in logical window units.
    pub(crate) position: [f32; 2],
    /// What the element it landed on, and every ancestor above it, permit.
    pub(crate) permissions: TouchActionPermissions,
    pub(crate) role: ContactRole,
}

impl Contact {
    /// How far the contact has travelled since it landed.
    pub(crate) fn travel(self) -> [f32; 2] {
        [
            self.position[0] - self.origin[0],
            self.position[1] - self.origin[1],
        ]
    }

    /// The travel a permitted axis may see. An axis the element forbids reads
    /// as no movement at all, so a contact that only moves along a forbidden
    /// axis never starts a pan.
    pub(crate) fn permitted(self, movement: [f32; 2]) -> [f32; 2] {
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
    pub(crate) fn resting_facts(self, button: UiPointerButton) -> UiPointerFacts {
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
            click_count: 1,
        }
    }
}

/// The pan one contact is driving.
#[derive(Clone, Copy)]
pub(crate) struct Pan {
    pub(crate) pointer: UiPointerId,
    /// Element the pan is addressed to.
    pub(crate) node: u32,
}

/// The pinch two contacts are driving.
#[derive(Clone, Copy)]
pub(crate) struct Pinch {
    pub(crate) pointers: [UiPointerId; 2],
    /// Element the pinch is addressed to: the nearest one containing both
    /// contacts, so a gesture spanning two children is reported to the parent
    /// that holds them.
    pub(crate) node: u32,
    /// Separation of the contacts when the pinch was recognized. The published
    /// scale is relative to it, so a pinch starts at exactly one.
    pub(crate) start_distance: f32,
    /// Angle of the line between the contacts when the pinch was recognized.
    pub(crate) start_angle: f32,
    /// Whether the pair has passed its slop and been published as a pinch.
    pub(crate) active: bool,
    /// Last pinch reported, so an end reports where the gesture left off even
    /// when the window has already dropped a contact.
    pub(crate) reported: UiActionPinch,
}

/// Everything gesture recognition remembers between frames on one canvas.
#[derive(Default)]
pub(crate) struct GestureState {
    pub(crate) contacts: Vec<Contact>,
    pub(crate) pan: Option<Pan>,
    pub(crate) pinch: Option<Pinch>,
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
    pub(crate) fn contact(&self, pointer: UiPointerId) -> Option<Contact> {
        self.contacts
            .iter()
            .find(|held| held.pointer == pointer)
            .copied()
    }

    /// Commit `pointer` to `role`.
    pub(crate) fn commit(&mut self, pointer: UiPointerId, role: ContactRole) {
        if let Some(contact) = self
            .contacts
            .iter_mut()
            .find(|contact| contact.pointer == pointer)
        {
            contact.role = role;
        }
    }
}

/// The focused field someone has typed into, and the text its binding asked it
/// to show since.
///
/// Typing into a Slint field ends its binding, and the field takes its bound
/// text again only while it is not focused, so what a person typed -- and
/// committed -- stays as they typed it until they leave the field. A binding
/// written meanwhile waits here instead of replacing it. A focused field
/// nobody has typed into still follows its binding, as Slint's does.
pub(crate) struct TypedField {
    pub(crate) control: u32,
    pub(crate) bound: Option<String>,
}

/// A field whose selection something moved since selection changes were last
/// published, and where the selection stood before the first move.
///
/// A selection is published once for all the moves between two flushes, and
/// only when it ends somewhere other than where it started. One an edit moved
/// is not published at all: the text change the edit publishes already says
/// the caret went with the text.
pub(crate) struct PendingTextSelection {
    pub(crate) control: u32,
    pub(crate) before: TextSelection,
    pub(crate) edited: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SplitGrab {
    pub(crate) pointer: UiPointerId,
    pub(crate) element: UiElementId,
    pub(crate) offset: f32,
}
