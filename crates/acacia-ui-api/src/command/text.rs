use crate::{UICommandId, UIStringRef};
crate::abi_record! {
    /// Text to put in place of what a text field has selected.
    pub struct UICommandTargetText {
        pub command: UICommandId,
        pub element: u64,
        pub text: UIStringRef,
    }
}
