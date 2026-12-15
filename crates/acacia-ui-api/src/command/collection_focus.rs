use crate::{UICollectionKey, UICommandId, UIElementId, UIStringRef};
crate::abi_record! {
    /// Focus a template-local element by full record key, materializing it if needed.
    pub struct UICommandCollectionFocus {
        pub command: UICommandId,
        pub element: UIElementId,
        pub key: UICollectionKey,
        pub local_id: UIStringRef,
    }
}
