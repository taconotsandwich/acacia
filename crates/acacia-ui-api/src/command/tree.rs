use crate::{UiBool, UiCollectionKey, UiCommandId, UiElementId};

crate::abi_record! {
    /// A tree view and one full record key, independent of row materialization.
    pub struct UiCommandTreeKey {
        pub command: UiCommandId,
        pub element: UiElementId,
        pub key: UiCollectionKey,
    }
}

crate::abi_record! {
    /// Expansion of one keyed record in one tree view.
    pub struct UiCommandTreeKeyFlag {
        pub command: UiCommandId,
        pub element: UiElementId,
        pub key: UiCollectionKey,
        pub expanded: UiBool,
    }
}
