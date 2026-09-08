use crate::{UiCollectionKey, UiCommandId, UiElementId, UiStringRef};

crate::abi_record! {
    /// Focus a template-local element by full record key, materializing it if needed.
    pub struct UiCommandCollectionFocus {
        pub command: UiCommandId,
        pub element: UiElementId,
        pub key: UiCollectionKey,
        pub local_id: UiStringRef,
    }
}
