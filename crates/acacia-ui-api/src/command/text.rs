use crate::{UiCommandId, UiElementId, UiStringRef};

crate::abi_record! {
    /// Text to put in place of what a text field has selected.
    pub struct UiCommandTargetText {
        pub command: UiCommandId,
        pub element: UiElementId,
        pub text: UiStringRef,
    }
}
