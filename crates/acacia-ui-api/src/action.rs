//! The single semantic action record every language surface reads.
//!
//! There is one action envelope and one payload union. Kinds and payloads are
//! not independent: the schema maps each kind to exactly one payload variant
//! and decoding rejects any other pair.

mod payload;

pub use payload::{
    UiActionCommand, UiActionDrag, UiActionMount, UiActionPayload, UiActionPayloadData,
    UiActionPayloadKind, UiActionPinch, UiActionPopupClosed, UiActionPopupOpened, UiActionScroll,
    UiActionSelection,
};

use crate::abi::{AbiError, AbiPayload8, AbiType};
use crate::arena::{UiSliceRef, UiStringRef};
use crate::ids::{UiActionCursor, UiElementId};
use crate::input::UiActionModifiers;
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
    /// The one payload variant this action kind is allowed to carry.
    pub const fn payload_kind(self) -> UiActionPayloadKind {
        match self {
            Self::Mounted | Self::Unmounted => UiActionPayloadKind::Mount,
            Self::PointerEnter
            | Self::PointerExit
            | Self::PointerMove
            | Self::PointerDown
            | Self::PointerUp
            | Self::PointerCancel
            | Self::Click
            | Self::Tap => UiActionPayloadKind::Pointer,
            Self::Scroll => UiActionPayloadKind::Scroll,
            Self::PanStart | Self::Pan | Self::PanEnd | Self::PanCancel => UiActionPayloadKind::Pan,
            Self::PinchStart | Self::Pinch | Self::PinchEnd | Self::PinchCancel => {
                UiActionPayloadKind::Pinch
            }
            Self::Focus | Self::Blur => UiActionPayloadKind::Focus,
            Self::ValueChanged => UiActionPayloadKind::Value,
            Self::TextChanged => UiActionPayloadKind::Text,
            Self::SelectionChanged => UiActionPayloadKind::Selection,
            Self::Submit | Self::Cancel | Self::Command => UiActionPayloadKind::Command,
            Self::DragStart
            | Self::Drag
            | Self::DragEnter
            | Self::DragLeave
            | Self::DragEnd
            | Self::DragCancel
            | Self::Drop => UiActionPayloadKind::Drag,
            Self::PopupOpened => UiActionPayloadKind::PopupOpened,
            Self::PopupClosed => UiActionPayloadKind::PopupClosed,
        }
    }

    /// Whether a pan action reports no movement of its own.
    const fn is_still_pan(self) -> bool {
        matches!(self, Self::PanStart | Self::PanEnd | Self::PanCancel)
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
        /// Element the action is addressed to.
        pub source: UiElementId,
        /// Which action this is.
        pub kind: UiActionKind,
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
        if this.payload.kind() != this.kind.payload_kind() {
            return Err(AbiError::PayloadKindMismatch {
                union_name: "UiActionPayload",
                kind: this.kind.to_u32(),
                payload: <UiActionPayload as AbiType>::ABI_NAME,
            });
        }
        if this.kind.is_still_pan() {
            if let UiActionPayloadData::Pan(facts) = this.payload.data()? {
                if facts.delta_x != 0.0 || facts.delta_y != 0.0 {
                    return Err(AbiError::OutOfRange {
                        record: "UiActionEvent",
                        field: "payload",
                    });
                }
            }
        }
    }
}

impl UiActionEvent {
    /// One action addressed to `source`, carrying `payload`.
    ///
    /// Returns `None` when the payload does not belong to the kind.
    pub fn new(
        frame: u64,
        sequence: u64,
        window: u64,
        source: UiElementId,
        kind: UiActionKind,
        modifiers: UiActionModifiers,
        payload: UiActionPayload,
    ) -> Option<Self> {
        if payload.kind() != kind.payload_kind() {
            return None;
        }
        Some(Self {
            frame,
            sequence,
            window,
            source,
            kind,
            modifiers,
            payload,
            authored_id: UiStringRef::EMPTY,
            collection_view: UiOptionElementId::none(),
            collection_key: UiOptionCollectionKey::none(),
        })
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
