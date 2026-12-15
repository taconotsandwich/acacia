use crate::{UICommandId, UIElementId, UIStringRef};
crate::abi_record! {
    /// Text to put in place of what a text field has selected.
    pub struct UICommandTargetText {
        pub command: UICommandId,
        pub element: UIElementId,
        pub text: UIStringRef,
    }
}
