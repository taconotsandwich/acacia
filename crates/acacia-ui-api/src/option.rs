//! The named `UiOption<T>` specializations.
//!
//! Optionality is a layout, not an annotation: every optional ABI field names
//! one of these records. An absent option carries a zero `present` flag and
//! zeroed value bytes, and decoding rejects anything else.

use crate::action::UiActionReadError;
use crate::command::UiCommandError;
use crate::geometry::UiElementRect;
use crate::ids::UiElementId;
use crate::style::UiLengthPercentage;
use crate::value::{UiCollectionKey, UiValue};

crate::abi_option! {
    /// An optional signed 64-bit integer.
    pub struct UiOptionI64(i64);
}

crate::abi_option! {
    /// An optional mounted element identity.
    pub struct UiOptionElementId(UiElementId);
}

crate::abi_option! {
    /// An optional element box.
    pub struct UiOptionElementRect(UiElementRect);
}

crate::abi_option! {
    /// An optional collection key.
    pub struct UiOptionCollectionKey(UiCollectionKey);
}

crate::abi_option! {
    /// An optional length or percentage.
    pub struct UiOptionLengthPercentage(UiLengthPercentage);
}

crate::abi_option! {
    /// An optional runtime value.
    pub struct UiOptionValue(UiValue);
}

crate::abi_option! {
    /// An optional command failure.
    pub struct UiOptionCommandError(UiCommandError);
}

crate::abi_option! {
    /// An optional action-stream read failure.
    pub struct UiOptionActionReadError(UiActionReadError);
}
