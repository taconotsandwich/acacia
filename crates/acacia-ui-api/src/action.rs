//! The single semantic action record every language surface reads.
//!
//! There is one action envelope and one payload union. What happened is the
//! envelope's event and phase; the event table maps each such pair to exactly
//! one payload shape and decoding rejects any other.

mod event;
mod payload;

pub use event::{UI_EVENT_TABLE, UiEventId, UiEventKey, UiEventPhase, UiEventRow};
pub use payload::{
    UiActionCommand, UiActionDrag, UiActionMount, UiActionPayload, UiActionPayloadData,
    UiActionPayloadKind, UiActionPinch, UiActionPopup, UiActionScroll,
};

use crate::abi::{AbiError, AbiPayload8, AbiType};
use crate::arena::{UiSliceRef, UiStringRef};
use crate::ids::{UiActionCursor, UiElementId, UiPropertyId};
use crate::input::{UiActionModifiers, UiPointerType};
use crate::option::{UiOptionActionReadError, UiOptionCollectionKey, UiOptionElementId};

crate::abi_enum! {
    /// Every semantic action the UI publishes.
    pub enum UiActionKind {
        /// The element entered the mounted tree.
        Mounted = 0,
        /// The element left the mounted tree.
        Unmounted = 1,
        /// A pointer entered the element.
        PointerEnter = 2,
        /// A pointer left the element.
        PointerExit = 3,
        /// A pointer moved over the element.
        PointerMove = 4,
        /// A pointer button went down on the element.
        PointerDown = 5,
        /// A pointer button came up on the element.
        PointerUp = 6,
        /// A pointer interaction was cancelled by the platform.
        PointerCancel = 7,
        /// An indirect pointer completed a click.
        Click = 8,
        /// A direct pointer completed a tap.
        Tap = 9,
        /// A wheel or trackpad scrolled over the element.
        Scroll = 10,
        /// A pan gesture started.
        PanStart = 11,
        /// A pan gesture moved.
        Pan = 12,
        /// A pan gesture finished.
        PanEnd = 13,
        /// A pan gesture was cancelled.
        PanCancel = 14,
        /// A pinch gesture started.
        PinchStart = 15,
        /// A pinch gesture moved.
        Pinch = 16,
        /// A pinch gesture finished.
        PinchEnd = 17,
        /// A pinch gesture was cancelled.
        PinchCancel = 18,
        /// The element received focus.
        Focus = 19,
        /// The element lost focus.
        Blur = 20,
        /// The control's value changed.
        ValueChanged = 21,
        /// The control's text changed.
        TextChanged = 22,
        /// The control's selection changed.
        SelectionChanged = 23,
        /// The element submitted.
        Submit = 24,
        /// The element cancelled.
        Cancel = 25,
        /// An authored semantic command fired.
        Command = 26,
        /// A drag started from the element.
        DragStart = 27,
        /// A drag moved.
        Drag = 28,
        /// A drag entered the element.
        DragEnter = 29,
        /// A drag left the element.
        DragLeave = 30,
        /// A drag finished.
        DragEnd = 31,
        /// A drag was cancelled.
        DragCancel = 32,
        /// A drag dropped on the element.
        Drop = 33,
        /// A popup owned by the element opened.
        PopupOpened = 34,
        /// A popup owned by the element closed.
        PopupClosed = 35,
    }
}

impl UiActionKind {
    /// The event and phase this kind is published as.
    pub const fn event(self) -> (UiEventId, UiEventPhase) {
        use UiEventId as Id;
        use UiEventPhase::{Cancel, End, Start, Update};
        match self {
            Self::Mounted => (Id::Mount, Start),
            Self::Unmounted => (Id::Mount, End),
            Self::PointerEnter => (Id::Hover, Start),
            Self::PointerMove => (Id::Hover, Update),
            Self::PointerExit => (Id::Hover, End),
            Self::PointerDown => (Id::Press, Start),
            Self::PointerUp => (Id::Press, End),
            Self::PointerCancel => (Id::Press, Cancel),
            Self::Click | Self::Tap => (Id::Click, End),
            Self::Scroll => (Id::Scroll, Update),
            Self::PanStart => (Id::Pan, Start),
            Self::Pan => (Id::Pan, Update),
            Self::PanEnd => (Id::Pan, End),
            Self::PanCancel => (Id::Pan, Cancel),
            Self::PinchStart => (Id::Pinch, Start),
            Self::Pinch => (Id::Pinch, Update),
            Self::PinchEnd => (Id::Pinch, End),
            Self::PinchCancel => (Id::Pinch, Cancel),
            Self::Focus => (Id::Focus, Start),
            Self::Blur => (Id::Focus, End),
            Self::ValueChanged | Self::TextChanged | Self::SelectionChanged => (Id::Change, End),
            Self::Submit => (Id::Submit, End),
            Self::Cancel => (Id::Submit, Cancel),
            Self::Command => (Id::Command, End),
            Self::DragStart => (Id::Drag, Start),
            Self::Drag => (Id::Drag, Update),
            Self::DragEnd => (Id::Drag, End),
            Self::DragCancel => (Id::Drag, Cancel),
            Self::DragEnter => (Id::DragOver, Start),
            Self::Drop => (Id::DragOver, End),
            Self::DragLeave => (Id::DragOver, Cancel),
            Self::PopupOpened => (Id::Popup, Start),
            Self::PopupClosed => (Id::Popup, End),
        }
    }

    /// The kind an action published as `key` is still read as.
    ///
    /// A click and a tap are one event told apart by the pointer that made it,
    /// and the three change kinds are one event told apart by its subject.
    /// A pair that never had a kind has none.
    fn of(key: UiEventKey, payload: &UiActionPayload) -> Option<Self> {
        use UiEventId as Id;
        use UiEventPhase::{Cancel, End, Start, Update};
        Some(match (key.id, key.phase) {
            (Id::Mount, Start) => Self::Mounted,
            (Id::Mount, End) => Self::Unmounted,
            (Id::Hover, Start) => Self::PointerEnter,
            (Id::Hover, Update) => Self::PointerMove,
            (Id::Hover, End) => Self::PointerExit,
            (Id::Press, Start) => Self::PointerDown,
            (Id::Press, End) => Self::PointerUp,
            (Id::Press, Cancel) => Self::PointerCancel,
            (Id::Click, End) => match payload.data() {
                Ok(UiActionPayloadData::Pointer(facts))
                    if facts.pointer_type != UiPointerType::Mouse =>
                {
                    Self::Tap
                }
                _ => Self::Click,
            },
            (Id::Scroll, Update) => Self::Scroll,
            (Id::Pan, Start) => Self::PanStart,
            (Id::Pan, Update) => Self::Pan,
            (Id::Pan, End) => Self::PanEnd,
            (Id::Pan, Cancel) => Self::PanCancel,
            (Id::Pinch, Start) => Self::PinchStart,
            (Id::Pinch, Update) => Self::Pinch,
            (Id::Pinch, End) => Self::PinchEnd,
            (Id::Pinch, Cancel) => Self::PinchCancel,
            (Id::Focus, Start) => Self::Focus,
            (Id::Focus, End) => Self::Blur,
            (Id::Change, End) => match UiPropertyId::new(key.subject) {
                UiPropertyId::TEXT => Self::TextChanged,
                UiPropertyId::SELECTED_INDEX | UiPropertyId::SELECTED_KEYS => {
                    Self::SelectionChanged
                }
                _ => Self::ValueChanged,
            },
            (Id::Command, End) => Self::Command,
            (Id::Submit, End) => Self::Submit,
            (Id::Submit, Cancel) => Self::Cancel,
            (Id::Drag, Start) => Self::DragStart,
            (Id::Drag, Update) => Self::Drag,
            (Id::Drag, End) => Self::DragEnd,
            (Id::Drag, Cancel) => Self::DragCancel,
            (Id::DragOver, Start) => Self::DragEnter,
            (Id::DragOver, End) => Self::Drop,
            (Id::DragOver, Cancel) => Self::DragLeave,
            (Id::Popup, Start) => Self::PopupOpened,
            (Id::Popup, End) => Self::PopupClosed,
            _ => return None,
        })
    }
}

crate::abi_record! {
    /// One published semantic action.
    ///
    /// `frame` and `sequence` order actions across the whole presentation;
    /// `sequence` is unique and strictly increasing for the life of the
    /// retained action stream.
    pub struct UiActionEvent {
        /// Frame that produced the action.
        pub frame: u64,
        /// Position of the action in the retained stream.
        pub sequence: u64,
        /// Window the action belongs to.
        pub window: u64,
        /// Element the record is delivered at.
        pub source: UiElementId,
        /// Deepest element the action happened on. It is `source` itself unless
        /// the record is the copy an ancestor asked for.
        pub origin: UiElementId,
        /// Which action this is.
        pub kind: UiActionKind,
        /// What the action is about.
        pub event: UiEventId,
        /// Which stage of the event this record reports.
        pub phase: UiEventPhase,
        /// What the event names: a property identifier for a change or a
        /// transition, a keyframes name identifier for an animation, and zero
        /// for every event that names nothing.
        pub subject: u32,
        /// Modifier keys held when the action occurred.
        pub modifiers: UiActionModifiers,
        /// Everything else the action reports.
        pub payload: UiActionPayload,
        /// Authored local id of the source control, captured when the action occurred.
        pub authored_id: UiStringRef,
        /// Collection view owning the source control, for a projected row.
        pub collection_view: UiOptionElementId,
        /// Stable row key at publication time, before the row can be recycled.
        pub collection_key: UiOptionCollectionKey,
    }
    validate(this) {
        if this.collection_view.is_present() != this.collection_key.is_present() {
            return Err(AbiError::OutOfRange { record: "UiActionEvent", field: "collection_key" });
        }
        if this.kind.event() != (this.event, this.phase) {
            return Err(AbiError::OutOfRange { record: "UiActionEvent", field: "kind" });
        }
        if this.event.payload_kind(this.phase) != Some(this.payload.kind()) {
            return Err(AbiError::PayloadKindMismatch {
                union_name: "UiActionPayload",
                kind: this.event.to_u32(),
                payload: <UiActionPayload as AbiType>::ABI_NAME,
            });
        }
        if this.event == UiEventId::Pan
            && this.phase != UiEventPhase::Update
            && let UiActionPayloadData::Pointer(facts) = this.payload.data()?
            && (facts.delta_x != 0.0 || facts.delta_y != 0.0)
        {
            return Err(AbiError::OutOfRange {
                record: "UiActionEvent",
                field: "payload",
            });
        }
    }
}

impl UiActionEvent {
    /// One action that happened on `source` and is delivered there, carrying
    /// `payload`.
    ///
    /// Returns `None` when the event table has no row for the pair `key`
    /// names, or the row carries a different payload.
    pub fn new(
        frame: u64,
        sequence: u64,
        window: u64,
        source: UiElementId,
        key: UiEventKey,
        modifiers: UiActionModifiers,
        payload: UiActionPayload,
    ) -> Option<Self> {
        if key.id.payload_kind(key.phase) != Some(payload.kind()) {
            return None;
        }
        Some(Self {
            frame,
            sequence,
            window,
            source,
            origin: source,
            kind: UiActionKind::of(key, &payload)?,
            event: key.id,
            phase: key.phase,
            subject: key.subject,
            modifiers,
            payload,
            authored_id: UiStringRef::EMPTY,
            collection_view: UiOptionElementId::none(),
            collection_key: UiOptionCollectionKey::none(),
        })
    }

    /// The event this action reports and the stage of it.
    pub const fn what(&self) -> (UiEventId, UiEventPhase) {
        (self.event, self.phase)
    }

    /// The property this action reports a change of, when it reports one.
    pub fn changed(&self) -> Option<UiPropertyId> {
        (self.event == UiEventId::Change).then(|| UiPropertyId::new(self.subject))
    }
}

crate::abi_record! {
    /// How far behind the retained action stream a stale cursor is.
    pub struct UiActionCursorOverrun {
        /// Oldest cursor the stream can still serve.
        pub oldest_available: UiActionCursor,
        /// Frame that produced the oldest retained action.
        pub oldest_frame: u64,
    }
}

crate::abi_union! {
    /// Why an action-stream read could not be served.
    pub struct UiActionReadError {
        /// Which read failure occurred.
        kind: UiActionReadErrorKind,
        /// Decoded read failure.
        data: UiActionReadErrorData,
        payload: AbiPayload8<16>,
        variants {
            /// The cursor was never issued by this stream.
            InvalidCursor = 0,
            /// The cursor is older than the retained window.
            CursorOverrun = 1 (overrun: UiActionCursorOverrun),
        }
    }
}

crate::abi_record! {
    /// One contiguous read of the retained action stream.
    ///
    /// `next_cursor` is where the next read starts. When `error` is present
    /// the batch carries no events.
    pub struct UiActionBatch {
        /// Cursor this read started at.
        pub first_cursor: UiActionCursor,
        /// Cursor the next read starts at.
        pub next_cursor: UiActionCursor,
        /// Why the read could not be served, when it could not.
        pub error: UiOptionActionReadError,
        /// Actions in the owning message arena.
        pub events: UiSliceRef<UiActionEvent>,
    }
    validate(this) {
        if this.error.is_present() && !this.events.is_empty() {
            return Err(AbiError::OutOfRange {
                record: "UiActionBatch",
                field: "events",
            });
        }
    }
}

#[cfg(test)]
#[path = "tests/action/mod.rs"]
mod tests;
