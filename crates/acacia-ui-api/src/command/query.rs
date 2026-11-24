use crate::{
    UiCollectionId, UiCollectionKey, UiCommandId, UiDocumentInstanceId, UiElementId, UiStringRef,
};

crate::abi_record! {
    pub struct UiCommandCanvas {
        pub command: UiCommandId,
        pub canvas: u64,
    }
}

crate::abi_record! {
    pub struct UiCommandFindElement {
        pub command: UiCommandId,
        pub document_instance: UiDocumentInstanceId,
        pub authored_id: UiStringRef,
    }
}

crate::abi_record! {
    pub struct UiCommandFindItem {
        pub command: UiCommandId,
        pub view: UiElementId,
        pub key: UiCollectionKey,
        pub authored_id: UiStringRef,
    }
}

crate::abi_record! {
    pub struct UiCommandCollection {
        pub command: UiCommandId,
        pub document_instance: UiDocumentInstanceId,
        pub collection: UiCollectionId,
    }
}

crate::abi_record! {
    pub struct UiCommandStateName {
        pub command: UiCommandId,
        pub name: UiStringRef,
    }
}

crate::abi_record! {
    /// Every element of one document that matches a selector list.
    pub struct UiCommandFindAll {
        pub command: UiCommandId,
        pub document_instance: UiDocumentInstanceId,
        pub selector: UiStringRef,
    }
}
