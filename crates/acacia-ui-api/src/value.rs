//! The canonical runtime value carried by control values, bindings, semantic
//! actions, and collection fields.

#[cfg(test)]
use acacia_core::{AssetId, Color};
use acacia_value::{Value, ValueShape};
#[cfg(test)]
use glam::{Vec2, Vec3, Vec4};
#[cfg(test)]
use uuid::Uuid;

use crate::abi::{AbiDecodeError, AbiPayload8, UIBool8};
#[cfg(test)]
use crate::arena::resolve_slice;
use crate::arena::{UISliceRef, UIStringRef, resolve_str};

crate::abi_enum! {
    /// Which of the two collection key spellings is active.
    pub enum UICollectionKeyKind {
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
    pub struct UICollectionKey {
        /// Which field carries the key.
        pub kind: UICollectionKeyKind,
        /// The integer key; zero unless `kind` is `Integer`.
        pub integer: i64,
        /// The text key; empty unless `kind` is `Text`.
        pub text: UIStringRef,
    }
    validate(this) {
        match this.kind {
            UICollectionKeyKind::Integer => {
                if !this.text.is_empty() || this.text.offset != 0 {
                    return Err(AbiDecodeError::ReservedNotZero {
                        record: "UICollectionKey",
                        field: "text",
                    });
                }
            }
            UICollectionKeyKind::Text => {
                if this.integer != 0 {
                    return Err(AbiDecodeError::ReservedNotZero {
                        record: "UICollectionKey",
                        field: "integer",
                    });
                }
            }
        }
    }
}

impl UICollectionKey {
    /// An integer key.
    pub const fn integer(value: i64) -> Self {
        Self {
            kind: UICollectionKeyKind::Integer,
            integer: value,
            text: UIStringRef::EMPTY,
        }
    }

    /// A text key stored at `text` in the owning message arena.
    pub const fn text(text: UIStringRef) -> Self {
        Self {
            kind: UICollectionKeyKind::Text,
            integer: 0,
            text,
        }
    }

    /// Canonical `acacia-value` shape carried by this key's spelling.
    pub const fn value_shape(self) -> ValueShape {
        match self.kind {
            UICollectionKeyKind::Integer => ValueShape::Int,
            UICollectionKeyKind::Text => ValueShape::String,
        }
    }

    /// Project this key into `Value::Int` or `Value::String`, resolving text against `arena`.
    pub(crate) fn to_canonical_value(self, arena: &[u8]) -> Option<Value> {
        match self.kind {
            UICollectionKeyKind::Integer => Some(Value::Int(self.integer)),
            UICollectionKeyKind::Text => resolve_str(arena, self.text).map(|text| Value::String(text.to_owned())),
        }
    }
}

crate::abi_union! {
    /// One canonical runtime value.
    pub struct UIValue {
        /// Which payload a `UIValue` carries.
        kind: UIValueKind,
        /// Decoded payload of a [`UIValue`].
        data: UIValueData,
        payload: AbiPayload8<24>,
        variants {
            /// No value.
            None = 0,
            /// A boolean.
            Boolean = 1 (value: UIBool8),
            /// A signed 64-bit integer.
            Integer = 2 (value: i64),
            /// A finite double.
            Number = 3 (value: f64),
            /// UTF-8 text in the owning message arena.
            Text = 4 (value: UIStringRef),
            /// Linear premultiplication-free RGBA.
            Color = 5 (value: [f32; 4]),
            /// A 16-byte asset identifier.
            AssetId = 6 (value: [u8; 16]),
            /// One collection key.
            CollectionKey = 7 (value: UICollectionKey),
            /// An ordered list of collection keys.
            CollectionKeys = 8 (value: UISliceRef<UICollectionKey>),
            /// A 2-component float vector.
            Vec2 = 9 (value: [f32; 2]),
            /// A 3-component float vector.
            Vec3 = 10 (value: [f32; 3]),
            /// A 4-component float vector.
            Vec4 = 11 (value: [f32; 4]),
        }
    }
}

impl UIValue {
    /// The empty value.
    pub fn none() -> Self {
        Self::new(UIValueData::None)
    }

    /// A boolean value.
    pub fn boolean(value: bool) -> Self {
        Self::new(UIValueData::Boolean(UIBool8::new(value)))
    }

    /// An integer value.
    pub fn integer(value: i64) -> Self {
        Self::new(UIValueData::Integer(value))
    }

    /// A finite double value.
    pub fn number(value: f64) -> Self {
        Self::new(UIValueData::Number(value))
    }

    /// Text stored in the owning message arena.
    pub fn text(value: UIStringRef) -> Self {
        Self::new(UIValueData::Text(value))
    }

    /// A linear RGBA color.
    #[doc(hidden)]
    pub fn color(value: [f32; 4]) -> Self {
        Self::new(UIValueData::Color(value))
    }

    /// An asset reference, as its canonical 16 identity bytes.
    #[doc(hidden)]
    pub fn asset(value: [u8; 16]) -> Self {
        Self::new(UIValueData::AssetId(value))
    }

    /// A 2-component float vector.
    #[doc(hidden)]
    pub fn vec2(value: [f32; 2]) -> Self {
        Self::new(UIValueData::Vec2(value))
    }

    /// A 3-component float vector.
    pub fn vec3(value: [f32; 3]) -> Self {
        Self::new(UIValueData::Vec3(value))
    }

    /// A 4-component float vector.
    pub fn vec4(value: [f32; 4]) -> Self {
        Self::new(UIValueData::Vec4(value))
    }

    /// Canonical `acacia-value` shape carried by this value, or `None` when empty or malformed.
    pub fn value_shape(&self) -> Option<ValueShape> {
        match self.data().ok()? {
            UIValueData::CollectionKey(key) => Some(key.value_shape()),
            _ => self.kind().value_shape(),
        }
    }

    /// Project this wire value into the closed canonical [`Value`] representation using `arena`.
    #[cfg(test)]
    pub(crate) fn to_canonical_value(self, arena: &[u8]) -> Option<Value> {
        match self.data().ok()? {
            UIValueData::None => None,
            UIValueData::Boolean(flag) => Some(Value::Bool(flag.get())),
            UIValueData::Integer(integer) => Some(Value::Int(integer)),
            UIValueData::Number(number) => Some(Value::Float(number)),
            UIValueData::Text(text) => resolve_str(arena, text).map(|s| Value::String(s.to_owned())),
            UIValueData::Color([r, g, b, a]) => Some(Value::Color(Color::new(r, g, b, a))),
            UIValueData::AssetId(bytes) => Some(Value::Asset(AssetId::from_uuid(Uuid::from_bytes(bytes)))),
            UIValueData::CollectionKey(key) => key.to_canonical_value(arena),
            UIValueData::CollectionKeys(keys) => resolve_slice(arena, keys)?
                .into_iter()
                .map(|key| key.to_canonical_value(arena))
                .collect::<Option<Vec<_>>>()
                .map(Value::List),
            UIValueData::Vec2(v) => Some(Value::Vec2(Vec2::from_array(v))),
            UIValueData::Vec3(v) => Some(Value::Vec3(Vec3::from_array(v))),
            UIValueData::Vec4(v) => Some(Value::Vec4(Vec4::from_array(v))),
        }
    }
}

impl UIValueKind {
    /// Canonical `acacia-value` shape when one fixed shape covers this kind.
    ///
    /// `CollectionKey` carries either an integer or text key and resolves dynamically on [`UIValue`].
    pub const fn value_shape(self) -> Option<ValueShape> {
        match self {
            Self::None | Self::CollectionKey => None,
            Self::Boolean => Some(ValueShape::Bool),
            Self::Integer => Some(ValueShape::Int),
            Self::Number => Some(ValueShape::Float),
            Self::Text => Some(ValueShape::String),
            Self::Color => Some(ValueShape::Color),
            Self::AssetId => Some(ValueShape::Asset),
            Self::CollectionKeys => Some(ValueShape::List),
            Self::Vec2 => Some(ValueShape::Vec2),
            Self::Vec3 => Some(ValueShape::Vec3),
            Self::Vec4 => Some(ValueShape::Vec4),
        }
    }
}

const _: () = {
    assert!(core::mem::size_of::<UIValue>() == 32);
    assert!(core::mem::align_of::<UIValue>() == 8);
};
