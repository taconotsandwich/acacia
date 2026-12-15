//! Binding slots, custom presentation states, and collection records.

use crate::abi::{AbiPayload8, UIBool};
use crate::arena::UISliceRef;
use crate::ids::{UIBindingId, UICollectionFieldId, UIStateId};
use crate::option::UIOptionCollectionKey;
use crate::value::{UICollectionKey, UIValue};

crate::abi_record! {
    /// A value written into one compiled binding slot.
    pub struct UIBindingUpdate {
        /// Binding slot being written.
        pub binding: UIBindingId,
        /// Value to write.
        pub value: UIValue,
    }
}

crate::abi_record! {
    /// A value read back out of one compiled binding slot.
    ///
    /// This is a distinct record from [`UIBindingUpdate`]: a readback is
    /// produced by the runtime and owns its arena for the reading frame.
    pub struct UIBindingReadback {
        /// Binding slot that was read.
        pub binding: UIBindingId,
        /// Value the slot currently holds.
        pub value: UIValue,
    }
}

crate::abi_record! {
    /// Whether one interned custom presentation state is set on an element.
    pub struct UICustomStateEntry {
        /// The custom state.
        pub state: UIStateId,
        /// One when the state is set.
        pub enabled: UIBool,
    }
}

crate::abi_record! {
    /// One field of one collection record.
    pub struct UICollectionFieldValue {
        /// Field within the record.
        pub field: UICollectionFieldId,
        /// Field value.
        pub value: UIValue,
    }
}

crate::abi_record! {
    /// One record of an authored collection.
    ///
    /// `fields` is sorted by field identifier and rejects duplicates when the
    /// record is applied, so a record has exactly one value per field.
    pub struct UICollectionRecord {
        /// Stable identity of the record.
        pub key: UICollectionKey,
        /// Parent record, for tree-shaped collections.
        pub parent: UIOptionCollectionKey,
        /// Field values in the owning message arena.
        pub fields: UISliceRef<UICollectionFieldValue>,
    }
}

crate::abi_record! {
    /// Insert one record after an existing sibling.
    pub struct UICollectionInsert {
        /// Sibling to insert after; absent inserts at the start.
        pub after_key: UIOptionCollectionKey,
        /// Record to insert.
        pub record: UICollectionRecord,
    }
}

crate::abi_record! {
    /// Replace some fields of one existing record.
    pub struct UICollectionUpdate {
        /// Record to update.
        pub key: UICollectionKey,
        /// Field values in the owning message arena.
        pub fields: UISliceRef<UICollectionFieldValue>,
    }
}

crate::abi_record! {
    /// Move one existing record after an existing sibling.
    pub struct UICollectionMove {
        /// Record to move.
        pub key: UICollectionKey,
        /// Sibling to move after; absent moves to the start.
        pub after_key: UIOptionCollectionKey,
    }
}

crate::abi_union! {
    /// One change in a collection diff. The whole batch validates before any
    /// of it is applied.
    pub struct UICollectionChange {
        /// Which change this is.
        kind: UICollectionChangeKind,
        /// Decoded change.
        data: UICollectionChangeData,
        payload: AbiPayload8<96>,
        variants {
            /// Insert a new record.
            Insert = 0 (insert: UICollectionInsert),
            /// Replace fields of an existing record.
            Update = 1 (update: UICollectionUpdate),
            /// Reorder an existing record.
            Move = 2 (moved: UICollectionMove),
            /// Remove an existing record.
            Remove = 3 (key: UICollectionKey),
            /// Remove every record.
            Clear = 4,
        }
    }
}
