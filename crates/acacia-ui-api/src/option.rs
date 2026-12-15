//! The named `UIOption<T>` specializations.
//!
//! Optionality is a layout, not an annotation: every optional ABI field names
//! one of these records. An absent option carries a zero `present` flag and
//! zeroed value bytes, and decoding rejects anything else.

use crate::action::UIActionReadError;
use crate::command::UICommandError;
use crate::geometry::UIElementRect;
use crate::ids::UIElementId;
use crate::style::UILengthPercentage;
use crate::value::{UICollectionKey, UIValue};

crate::abi_option! {
    /// An optional signed 64-bit integer.
    pub struct UIOptionI64(i64);
}

crate::abi_option! {
    /// An optional mounted element identity.
    pub struct UIOptionElementId(UIElementId);
}

crate::abi_option! {
    /// An optional element box.
    pub struct UIOptionElementRect(UIElementRect);
}

crate::abi_option! {
    /// An optional collection key.
    pub struct UIOptionCollectionKey(UICollectionKey);
}

crate::abi_option! {
    /// An optional length or percentage.
    pub struct UIOptionLengthPercentage(UILengthPercentage);
}

crate::abi_option! {
    /// An optional runtime value.
    pub struct UIOptionValue(UIValue);
}

crate::abi_option! {
    /// An optional command failure.
    pub struct UIOptionCommandError(UICommandError);
}

crate::abi_option! {
    /// An optional action-stream read failure.
    pub struct UIOptionActionReadError(UIActionReadError);
}
