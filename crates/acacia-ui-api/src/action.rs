//! The single semantic action record every language surface reads.
//!
//! There is one action envelope and one payload union. What happened is the
//! envelope's event and phase; the event table maps each such pair to exactly
//! one payload shape and decoding rejects any other.

mod event;
mod payload;

pub use event::{
    UI_EVENT_NAMES, UI_EVENT_TABLE, UIDispatchPhase, UIEventId, UIEventKey, UIEventNameRow, UIEventPhase, UIEventRow,
    UIEventSet,
};
pub use payload::{
    UIActionCommand, UIActionDrag, UIActionMount, UIActionPayload, UIActionPayloadData, UIActionPayloadKind,
    UIActionPinch, UIActionPopup, UIActionScroll, UIActionWheel,
};

use crate::abi::{AbiDecodeError, AbiPayload8, AbiType, UIReserved32};
use crate::arena::{UISliceRef, UIStringRef};
use crate::ids::{UIActionCursor, UIElementId, UIPropertyId};
use crate::input::UIActionModifiers;
use crate::option::{UIOptionActionReadError, UIOptionCollectionKey, UIOptionElementId};

crate::abi_record! {
    /// One published semantic action.
    ///
    /// `frame` and `sequence` order actions across the whole presentation;
    /// `sequence` is unique and strictly increasing for the life of the
    /// retained action stream.
    pub struct UIActionEvent {
        /// Frame that produced the action.
        pub frame: u64,
        /// Position of the action in the retained stream.
        pub sequence: u64,
        /// Window the action belongs to.
        pub window: u64,
        /// Element the record is delivered at.
        pub source: UIElementId,
        /// Deepest element the action happened on. It is `source` itself unless
        /// the record is the copy an ancestor asked for.
        pub origin: UIElementId,
        /// What the action is about.
        pub event: UIEventId,
        /// Which stage of the event this record reports.
        pub phase: UIEventPhase,
        /// What the event names: a property identifier for a change or a
        /// transition, a keyframes name identifier for an animation, and zero
        /// for every event that names nothing.
        pub subject: u32,
        /// Modifier keys held when the action occurred.
        pub modifiers: UIActionModifiers,
        /// Everything else the action reports.
        pub payload: UIActionPayload,
        /// Authored local id of the source control, captured when the action occurred.
        pub authored_id: UIStringRef,
        /// Collection view owning the source control, for a projected row.
        pub collection_view: UIOptionElementId,
        /// Stable row key at publication time, before the row can be recycled.
        pub collection_key: UIOptionCollectionKey,
        /// How this action reached its source during dispatch.
        pub dispatch_phase: UIDispatchPhase,
        /// Must be zero.
        #[doc(hidden)]
        pub reserved: UIReserved32,
    }
    validate(this) {
        if this.collection_view.is_present() != this.collection_key.is_present() {
            return Err(AbiDecodeError::OutOfRange { record: "UIActionEvent", field: "collection_key" });
        }
        if this.event.payload_kind(this.phase) != Some(this.payload.kind()) {
            return Err(AbiDecodeError::PayloadKindMismatch {
                union_name: "UIActionPayload",
                kind: this.event.to_u32(),
                payload: <UIActionPayload as AbiType>::ABI_NAME,
            });
        }
        if this.event == UIEventId::Pan
            && this.phase != UIEventPhase::Update
            && let UIActionPayloadData::Pointer(facts) = this.payload.data()?
            && (facts.delta_x != 0.0 || facts.delta_y != 0.0)
        {
            return Err(AbiDecodeError::OutOfRange {
                record: "UIActionEvent",
                field: "payload",
            });
        }
    }
}

impl UIActionEvent {
    /// One action that happened on `source` and is delivered there, carrying
    /// `payload`.
    ///
    /// Returns `None` when the event table has no row for the pair `key`
    /// names, or the row carries a different payload.
    pub fn new(
        frame: u64,
        sequence: u64,
        window: u64,
        source: UIElementId,
        key: UIEventKey,
        modifiers: UIActionModifiers,
        payload: UIActionPayload,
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
            authored_id: UIStringRef::EMPTY,
            collection_view: UIOptionElementId::none(),
            collection_key: UIOptionCollectionKey::none(),
            dispatch_phase: UIDispatchPhase::Target,
            reserved: UIReserved32::ZERO,
        })
    }

    /// The event this action reports and the stage of it.
    pub const fn what(&self) -> (UIEventId, UIEventPhase) {
        (self.event, self.phase)
    }

    /// The property edited by an input or a change action.
    pub fn edited(&self) -> Option<UIPropertyId> {
        matches!(self.event, UIEventId::Input | UIEventId::Change).then(|| UIPropertyId::new(self.subject))
    }

    /// The property this action reports a change of, when it reports one.
    pub fn changed(&self) -> Option<UIPropertyId> {
        (self.event == UIEventId::Change).then(|| UIPropertyId::new(self.subject))
    }
}

crate::abi_record! {
    /// How far behind the retained action stream a stale cursor is.
    pub struct UIActionCursorOverrun {
        /// Oldest cursor the stream can still serve.
        pub oldest_available: UIActionCursor,
        /// Frame that produced the oldest retained action.
        pub oldest_frame: u64,
    }
}

crate::abi_union! {
    /// Why an action-stream read could not be served.
    pub struct UIActionReadError {
        /// Which read failure occurred.
        kind: UIActionReadErrorKind,
        /// Decoded read failure.
        data: UIActionReadErrorData,
        payload: AbiPayload8<16>,
        variants {
            /// The cursor was never issued by this stream.
            InvalidCursor = 0,
            /// The cursor is older than the retained window.
            CursorOverrun = 1 (overrun: UIActionCursorOverrun),
        }
    }
}

crate::abi_record! {
    /// One contiguous read of the retained action stream.
    ///
    /// `next_cursor` is where the next read starts. When `error` is present
    /// the batch carries no events.
    pub struct UIActionBatch {
        /// Cursor this read started at.
        pub first_cursor: UIActionCursor,
        /// Cursor the next read starts at.
        pub next_cursor: UIActionCursor,
        /// Why the read could not be served, when it could not.
        pub error: UIOptionActionReadError,
        /// Actions in the owning message arena.
        pub events: UISliceRef<UIActionEvent>,
    }
    validate(this) {
        if this.error.is_present() && !this.events.is_empty() {
            return Err(AbiDecodeError::OutOfRange {
                record: "UIActionBatch",
                field: "events",
            });
        }
    }
}

#[cfg(test)]
#[path = "tests/action/mod.rs"]
mod tests;
