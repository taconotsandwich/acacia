//! Binding slots, custom presentation states, and collection records.

use crate::abi::{AbiPayload8, UiBool};
use crate::arena::UiSliceRef;
use crate::ids::{UiBindingId, UiCollectionFieldId, UiStateId};
use crate::option::UiOptionCollectionKey;
use crate::value::{UiCollectionKey, UiValue};

crate::abi_record! {
    /// A value written into one compiled binding slot.
    pub struct UiBindingUpdate {
        /// Binding slot being written.
        pub binding: UiBindingId,
        /// Value to write.
        pub value: UiValue,
    }
}

crate::abi_record! {
    /// A value read back out of one compiled binding slot.
    ///
    /// This is a distinct record from [`UiBindingUpdate`]: a readback is
    /// produced by the runtime and owns its arena for the reading frame.
    pub struct UiBindingReadback {
        /// Binding slot that was read.
        pub binding: UiBindingId,
        /// Value the slot currently holds.
        pub value: UiValue,
    }
}

crate::abi_record! {
    /// Whether one interned custom presentation state is set on an element.
    pub struct UiCustomStateEntry {
        /// The custom state.
        pub state: UiStateId,
        /// One when the state is set.
        pub enabled: UiBool,
    }
}

crate::abi_record! {
    /// One field of one collection record.
    pub struct UiCollectionFieldValue {
        /// Field within the record.
        pub field: UiCollectionFieldId,
        /// Field value.
        pub value: UiValue,
    }
}

crate::abi_record! {
    /// One record of an authored collection.
    ///
    /// `fields` is sorted by field identifier and rejects duplicates when the
    /// record is applied, so a record has exactly one value per field.
    pub struct UiCollectionRecord {
        /// Stable identity of the record.
        pub key: UiCollectionKey,
        /// Parent record, for tree-shaped collections.
        pub parent: UiOptionCollectionKey,
        /// Field values in the owning message arena.
        pub fields: UiSliceRef<UiCollectionFieldValue>,
    }
}

crate::abi_record! {
    /// Insert one record after an existing sibling.
    pub struct UiCollectionInsert {
        /// Sibling to insert after; absent inserts at the start.
        pub after_key: UiOptionCollectionKey,
        /// Record to insert.
        pub record: UiCollectionRecord,
    }
}

crate::abi_record! {
    /// Replace some fields of one existing record.
    pub struct UiCollectionUpdate {
        /// Record to update.
        pub key: UiCollectionKey,
        /// Field values in the owning message arena.
        pub fields: UiSliceRef<UiCollectionFieldValue>,
    }
}

crate::abi_record! {
    /// Move one existing record after an existing sibling.
    pub struct UiCollectionMove {
        /// Record to move.
        pub key: UiCollectionKey,
        /// Sibling to move after; absent moves to the start.
        pub after_key: UiOptionCollectionKey,
    }
}

crate::abi_union! {
    /// One change in a collection diff. The whole batch validates before any
    /// of it is applied.
    pub struct UiCollectionChange {
        /// Which change this is.
        kind: UiCollectionChangeKind,
        /// Decoded change.
        data: UiCollectionChangeData,
        payload: AbiPayload8<96>,
        variants {
            /// Insert a new record.
            Insert = 0 (insert: UiCollectionInsert),
            /// Replace fields of an existing record.
            Update = 1 (update: UiCollectionUpdate),
            /// Reorder an existing record.
            Move = 2 (moved: UiCollectionMove),
            /// Remove an existing record.
            Remove = 3 (key: UiCollectionKey),
            /// Remove every record.
            Clear = 4,
        }
    }
}
