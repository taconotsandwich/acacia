//! The canonical runtime value carried by control values, bindings, semantic
//! actions, and collection fields.

use crate::abi::{AbiError, AbiPayload8, UiBool8};
use crate::arena::{UiSliceRef, UiStringRef};

crate::abi_enum! {
    /// Which of the two collection key spellings is active.
    pub enum UiCollectionKeyKind {
        /// A stable integer key.
        Integer = 0,
        /// A stable text key.
        Text = 1,
    }
}

crate::abi_record! {
    /// Stable identity of one record inside an authored collection.
    ///
    /// Integer zero and the empty string are both valid keys, so the active
    /// spelling is carried by `kind` rather than inferred from the payload.
    /// The inactive field is always zero.
    pub struct UiCollectionKey {
        /// Which field carries the key.
        pub kind: UiCollectionKeyKind,
        /// The integer key; zero unless `kind` is `Integer`.
        pub integer: i64,
        /// The text key; empty unless `kind` is `Text`.
        pub text: UiStringRef,
    }
    validate(this) {
        match this.kind {
            UiCollectionKeyKind::Integer => {
                if !this.text.is_empty() || this.text.offset != 0 {
                    return Err(AbiError::ReservedNotZero {
                        record: "UiCollectionKey",
                        field: "text",
                    });
                }
            }
            UiCollectionKeyKind::Text => {
                if this.integer != 0 {
                    return Err(AbiError::ReservedNotZero {
                        record: "UiCollectionKey",
                        field: "integer",
                    });
                }
            }
        }
    }
}

impl UiCollectionKey {
    /// An integer key.
    pub const fn integer(value: i64) -> Self {
        Self {
            kind: UiCollectionKeyKind::Integer,
            integer: value,
            text: UiStringRef::EMPTY,
        }
    }

    /// A text key stored at `text` in the owning message arena.
    pub const fn text(text: UiStringRef) -> Self {
        Self {
            kind: UiCollectionKeyKind::Text,
            integer: 0,
            text,
        }
    }
}

crate::abi_union! {
    /// One canonical runtime value.
    pub struct UiValue {
        /// Which payload a `UiValue` carries.
        kind: UiValueKind,
        /// Decoded payload of a [`UiValue`].
        data: UiValueData,
        payload: AbiPayload8<24>,
        variants {
            /// No value.
            None = 0,
            /// A boolean.
            Boolean = 1 (value: UiBool8),
            /// A signed 64-bit integer.
            Integer = 2 (value: i64),
            /// A finite double.
            Number = 3 (value: f64),
            /// UTF-8 text in the owning message arena.
            Text = 4 (value: UiStringRef),
            /// Linear premultiplication-free RGBA.
            Color = 5 (value: [f32; 4]),
            /// A 16-byte asset identifier.
            AssetId = 6 (value: [u8; 16]),
            /// One collection key.
            CollectionKey = 7 (value: UiCollectionKey),
            /// An ordered list of collection keys.
            CollectionKeys = 8 (value: UiSliceRef<UiCollectionKey>),
        }
    }
}

impl UiValue {
    /// The empty value.
    pub fn none() -> Self {
        Self::new(UiValueData::None)
    }

    /// A boolean value.
    pub fn boolean(value: bool) -> Self {
        Self::new(UiValueData::Boolean(UiBool8::new(value)))
    }

    /// An integer value.
    pub fn integer(value: i64) -> Self {
        Self::new(UiValueData::Integer(value))
    }

    /// A finite double value.
    pub fn number(value: f64) -> Self {
        Self::new(UiValueData::Number(value))
    }

    /// Text stored in the owning message arena.
    pub fn text(value: UiStringRef) -> Self {
        Self::new(UiValueData::Text(value))
    }

    /// A linear RGBA color.
    pub fn color(value: [f32; 4]) -> Self {
        Self::new(UiValueData::Color(value))
    }

    /// An asset reference, as its canonical 16 identity bytes.
    pub fn asset(value: [u8; 16]) -> Self {
        Self::new(UiValueData::AssetId(value))
    }
}

const _: () = {
    assert!(core::mem::size_of::<UiValue>() == 32);
    assert!(core::mem::align_of::<UiValue>() == 8);
};
