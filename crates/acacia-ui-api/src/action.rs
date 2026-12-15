//! The single semantic action record every language surface reads.
//!
//! There is one action envelope and one payload union. What happened is the
//! envelope's event and phase; the event table maps each such pair to exactly
//! one payload shape and decoding rejects any other.

mod event;
mod payload;

pub use event::{
    UI_EVENT_NAMES, UI_EVENT_TABLE, UiDispatchPhase, UiEventId, UiEventKey, UiEventNameRow, UiEventPhase, UiEventRow,
    UiEventSet,
};
pub use payload::{
    UiActionCommand, UiActionDrag, UiActionMount, UiActionPayload, UiActionPayloadData, UiActionPayloadKind,
    UiActionPinch, UiActionPopup, UiActionScroll, UiActionWheel,
};

use crate::abi::{AbiDecodeError, AbiPayload8, AbiType, UiReserved32};
use crate::arena::{UiSliceRef, UiStringRef};
use crate::ids::{UiActionCursor, UiElementId, UiPropertyId};
use crate::input::UiActionModifiers;
use crate::option::{UiOptionActionReadError, UiOptionCollectionKey, UiOptionElementId};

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
        /// How this action reached its source during dispatch.
        pub dispatch_phase: UiDispatchPhase,
        /// Must be zero.
        pub reserved: UiReserved32,
    }
    validate(this) {
        if this.collection_view.is_present() != this.collection_key.is_present() {
            return Err(AbiDecodeError::OutOfRange { record: "UiActionEvent", field: "collection_key" });
        }
        if this.event.payload_kind(this.phase) != Some(this.payload.kind()) {
            return Err(AbiDecodeError::PayloadKindMismatch {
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
            return Err(AbiDecodeError::OutOfRange {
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
            event: key.id,
            phase: key.phase,
            subject: key.subject,
            modifiers,
            payload,
            authored_id: UiStringRef::EMPTY,
            collection_view: UiOptionElementId::none(),
            collection_key: UiOptionCollectionKey::none(),
            dispatch_phase: UiDispatchPhase::Target,
            reserved: UiReserved32::ZERO,
        })
    }

    /// The event this action reports and the stage of it.
    pub const fn what(&self) -> (UiEventId, UiEventPhase) {
        (self.event, self.phase)
    }

    /// The property edited by an input or a change action.
    pub fn edited(&self) -> Option<UiPropertyId> {
        matches!(self.event, UiEventId::Input | UiEventId::Change).then(|| UiPropertyId::new(self.subject))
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
            return Err(AbiDecodeError::OutOfRange {
                record: "UiActionBatch",
                field: "events",
            });
        }
    }
}

#[cfg(test)]
#[path = "tests/action/mod.rs"]
mod tests;
