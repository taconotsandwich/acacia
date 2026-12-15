use crate::{UICollectionId, UICollectionKey, UICommandId, UIDocumentInstanceId, UIElementId, UIStringRef};
crate::abi_record! {
    pub struct UICommandCanvas {
        pub command: UICommandId,
        pub canvas: u64,
    }
}

crate::abi_record! {
    pub struct UICommandFindElement {
        pub command: UICommandId,
        pub document_instance: UIDocumentInstanceId,
        pub authored_id: UIStringRef,
    }
}

crate::abi_record! {
    pub struct UICommandFindItem {
        pub command: UICommandId,
        pub view: UIElementId,
        pub key: UICollectionKey,
        pub authored_id: UIStringRef,
    }
}

crate::abi_record! {
    pub struct UICommandCollection {
        pub command: UICommandId,
        pub document_instance: UIDocumentInstanceId,
        pub collection: UICollectionId,
    }
}

crate::abi_record! {
    pub struct UICommandStateName {
        pub command: UICommandId,
        pub name: UIStringRef,
    }
}

crate::abi_record! {
    /// Every element of one document that matches a selector list.
    pub struct UICommandFindAll {
        pub command: UICommandId,
        pub document_instance: UIDocumentInstanceId,
        pub selector: UIStringRef,
    }
}
