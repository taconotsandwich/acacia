use crate::{UIBool, UICollectionKey, UICommandId, UIElementId};
crate::abi_record! {
    /// A tree view and one full record key, independent of row materialization.
    pub struct UICommandTreeKey {
        pub command: UICommandId,
        pub element: UIElementId,
        pub key: UICollectionKey,
    }
}

crate::abi_record! {
    /// Expansion of one keyed record in one tree view.
    pub struct UICommandTreeKeyFlag {
        pub command: UICommandId,
        pub element: UIElementId,
        pub key: UICollectionKey,
        pub expanded: UIBool,
    }
}
