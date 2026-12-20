//! The single semantic action record every language surface reads.
//!
//! There is one action envelope and one payload union. What happened is the
//! envelope's event and phase; the event table maps each such pair to exactly
//! one payload shape and decoding rejects any other.

mod event;
mod payload;

pub use event::{
    UI_EVENT_NAMES, UI_EVENT_TABLE, UIDispatchPhase, UIEventId, UIEventKey, UIEventNameRow, UIEventPhase, UIEventRow,
    UIEventSet, dom_event_name, dom_event_pairs, is_dom_event_name,
};
pub use payload::{
    UIActionCommand, UIActionDrag, UIActionPayload, UIActionPayloadData, UIActionPayloadKind, UIActionPopup,
    UIActionScroll, UIActionWheel,
};

use crate::abi::{AbiDecodeError, AbiType, UIReserved32};
use crate::arena::UIStringRef;
use crate::ids::{UIElementId, UIPropertyId};
use crate::input::UIActionModifiers;
use crate::option::{UIOptionCollectionKey, UIOptionElementId};

crate::abi_record! {
    /// Internal wire record for one published UI event inside `EngineEventQueue`
    /// and listener callback dispatch.
    pub struct UIEventRecord {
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
            return Err(AbiDecodeError::OutOfRange { record: "UIEventRecord", field: "collection_key" });
        }
        if this.event.payload_kind(this.phase) != Some(this.payload.kind()) {
            return Err(AbiDecodeError::PayloadKindMismatch {
                union_name: "UIActionPayload",
                kind: this.event.to_u32(),
                payload: <UIActionPayload as AbiType>::ABI_NAME,
            });
        }
    }
}

impl UIEventRecord {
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

#[cfg(test)]
#[path = "tests/action/mod.rs"]
mod tests;
