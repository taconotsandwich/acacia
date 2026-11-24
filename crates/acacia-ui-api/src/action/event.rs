//! What a semantic action is about, which stage of it a record reports, and
//! the one payload shape each such pair carries.
//!
//! An action's identity is a number looked up in a table rather than a variant
//! of the payload union. Publishing something new adds an identifier or a row
//! here; no record changes its layout for it.

use super::payload::UiActionPayloadKind;
use crate::ids::UiPropertyId;

crate::abi_enum! {
    /// What a semantic action is about.
    ///
    /// An identifier is permanent: it is never renumbered and never reused.
    pub enum UiEventId {
        /// The element entered or left the mounted tree.
        Mount = 0,
        /// A pointer is over the element.
        Hover = 1,
        /// A pointer button is held on the element.
        Press = 2,
        /// A pointer completed a click or a tap; the pointer type says which.
        Click = 3,
        /// A box scrolled: each movement is an `Update`, and the box says it
        /// came to rest with one `End` once nothing moves or holds it.
        Scroll = 4,
        /// A pan gesture.
        Pan = 5,
        /// A pinch gesture.
        Pinch = 6,
        /// Focus arrived at or left the element.
        Focus = 7,
        /// A property of the element changed; the subject names the property.
        Change = 8,
        /// An authored semantic command fired.
        Command = 9,
        /// The element submitted or cancelled.
        Submit = 10,
        /// A drag, reported to the element it started from.
        Drag = 11,
        /// A drag, reported to the element it is over.
        DragOver = 12,
        /// A popup owned by the element opened or closed.
        Popup = 13,
        /// A key went down or up. Reserved: no row publishes it yet.
        Key = 14,
        /// A style transition ran; the subject names the property.
        Transition = 15,
        /// A keyframe animation ran; the subject names the keyframes.
        Animation = 16,
        /// The element's layout was resolved.
        Layout = 17,
        /// A resource the element shows finished loading. Reserved: no row
        /// publishes it yet.
        Load = 18,
    }
}

crate::abi_enum! {
    /// Which stage of an event a record reports.
    ///
    /// These four are the whole set. An event that happens at one instant
    /// publishes `End` alone.
    pub enum UiEventPhase {
        /// The event began.
        Start = 0,
        /// The event continued.
        Update = 1,
        /// The event completed.
        End = 2,
        /// The event was abandoned before it completed.
        Cancel = 3,
    }
}

/// One row of the event table: a pair the UI publishes and the payload shape
/// that pair carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiEventRow {
    /// What the action is about.
    pub id: UiEventId,
    /// Which stage of it the row describes.
    pub phase: UiEventPhase,
    /// The one payload shape the pair carries.
    pub payload: UiActionPayloadKind,
}

const fn row(id: UiEventId, phase: UiEventPhase, payload: UiActionPayloadKind) -> UiEventRow {
    UiEventRow { id, phase, payload }
}

/// Every `(event, phase)` pair the UI publishes, with its payload shape.
///
/// This is the only place a pair is tied to a shape. A pair with no row is
/// never published and is refused on decode.
pub const UI_EVENT_TABLE: &[UiEventRow] = {
    use UiActionPayloadKind as Shape;
    use UiEventId as Id;
    use UiEventPhase::{Cancel, End, Start, Update};
    &[
        row(Id::Mount, Start, Shape::Mount),
        row(Id::Mount, End, Shape::Mount),
        row(Id::Hover, Start, Shape::Pointer),
        row(Id::Hover, Update, Shape::Pointer),
        row(Id::Hover, End, Shape::Pointer),
        row(Id::Press, Start, Shape::Pointer),
        row(Id::Press, End, Shape::Pointer),
        row(Id::Press, Cancel, Shape::Pointer),
        row(Id::Click, End, Shape::Pointer),
        row(Id::Scroll, Update, Shape::Scroll),
        row(Id::Scroll, End, Shape::None),
        row(Id::Pan, Start, Shape::Pointer),
        row(Id::Pan, Update, Shape::Pointer),
        row(Id::Pan, End, Shape::Pointer),
        row(Id::Pan, Cancel, Shape::Pointer),
        row(Id::Pinch, Start, Shape::Pinch),
        row(Id::Pinch, Update, Shape::Pinch),
        row(Id::Pinch, End, Shape::Pinch),
        row(Id::Pinch, Cancel, Shape::Pinch),
        row(Id::Focus, Start, Shape::Focus),
        row(Id::Focus, End, Shape::Focus),
        row(Id::Change, End, Shape::Value),
        row(Id::Command, End, Shape::Command),
        row(Id::Submit, End, Shape::Command),
        row(Id::Submit, Cancel, Shape::Command),
        row(Id::Drag, Start, Shape::Drag),
        row(Id::Drag, Update, Shape::Drag),
        row(Id::Drag, End, Shape::Drag),
        row(Id::Drag, Cancel, Shape::Drag),
        row(Id::DragOver, Start, Shape::Drag),
        row(Id::DragOver, End, Shape::Drag),
        row(Id::DragOver, Cancel, Shape::Drag),
        row(Id::Popup, Start, Shape::Popup),
        row(Id::Popup, End, Shape::Popup),
        row(Id::Transition, Start, Shape::None),
        row(Id::Transition, End, Shape::None),
        row(Id::Transition, Cancel, Shape::None),
        row(Id::Animation, Start, Shape::None),
        row(Id::Animation, End, Shape::None),
        row(Id::Animation, Cancel, Shape::None),
        row(Id::Layout, End, Shape::None),
    ]
};

/// What one action reports: an event, the stage of it, and what it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiEventKey {
    /// What the action is about.
    pub id: UiEventId,
    /// Which stage of the event the action reports.
    pub phase: UiEventPhase,
    /// What the event names, or zero when it names nothing.
    pub subject: u32,
}

impl UiEventKey {
    /// The change of `property`.
    pub const fn change(property: UiPropertyId) -> Self {
        Self {
            id: UiEventId::Change,
            phase: UiEventPhase::End,
            subject: property.get(),
        }
    }

    /// `phase` of a transition of `property`.
    pub const fn transition(property: UiPropertyId, phase: UiEventPhase) -> Self {
        Self {
            id: UiEventId::Transition,
            phase,
            subject: property.get(),
        }
    }

    /// `phase` of a run of the `@keyframes` rule `name`.
    ///
    /// The subject is the identifier the name derives, the same number every
    /// language surface derives an authored name to, so a listener names the
    /// animation it waits for without asking a running engine.
    pub const fn animation(name: &str, phase: UiEventPhase) -> Self {
        Self {
            id: UiEventId::Animation,
            phase,
            subject: crate::ids::derived_id(name),
        }
    }
}

impl UiEventId {
    /// This event's bit in a set of events, such as the set an element asks
    /// to hear from the elements below it.
    pub const fn bit(self) -> u32 {
        1 << self as u32
    }

    /// This event at `phase`, naming nothing.
    pub const fn at(self, phase: UiEventPhase) -> UiEventKey {
        UiEventKey {
            id: self,
            phase,
            subject: 0,
        }
    }

    /// The payload shape this event carries at `phase`, when the pair is
    /// published at all.
    pub const fn payload_kind(self, phase: UiEventPhase) -> Option<UiActionPayloadKind> {
        let mut index = 0;
        while index < UI_EVENT_TABLE.len() {
            let row = UI_EVENT_TABLE[index];
            if row.id as u32 == self as u32 && row.phase as u32 == phase as u32 {
                return Some(row.payload);
            }
            index += 1;
        }
        None
    }
}
