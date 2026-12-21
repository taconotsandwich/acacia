use crate::{UICollectionKey, UICommandId, UIStringRef};
crate::abi_record! {
    /// Focus a template-local element by full record key, materializing it if needed.
    pub struct UICommandCollectionFocus {
        pub command: UICommandId,
        pub element: u64,
        pub key: UICollectionKey,
        pub local_id: UIStringRef,
    }
}
