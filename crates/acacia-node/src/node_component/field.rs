//! Leaf-field conversions for derived component descriptors.
//!
//! One implementation of [`DescriptorField`] carries everything the generated
//! code needs to know about a field's type: the `FieldType` it reports to the
//! editor and the managed side, the value it takes when an authored table omits
//! its key, its wire encoding, and the diagnostics a bad value produces. The
//! diagnostics reproduce the wording the hand-written descriptors used, so a
//! migrated component keeps its error text.

use acacia_api_desc::{FieldType, RoleScope};
use acacia_app::{SortLayer, SortOrder};
use acacia_binary::Value;
use acacia_core::{Asset, AssetId, AssetRef, ClockId, Color, ShadowCastingMode, WindowId};
use acacia_loader::Handle;

use crate::error::NodeError;

/// A field type a derived component descriptor can describe and transcode.
pub trait DescriptorField: Sized {
    /// The schema type this field reports.
    fn descriptor_field_type() -> FieldType;

    /// The value the decoder substitutes when the authored table has no entry
    /// for this field. A field whose default differs from its type's default
    /// spells it with `#[node_component(default = ...)]`.
    fn descriptor_default() -> Self;

    fn encode_field(&self) -> Value;

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError>;
}

/// The `component: field: message` shape every descriptor decode error uses.
pub fn field_error(component: &str, field: &str, message: impl Into<String>) -> NodeError {
    NodeError::ComponentDeserialize {
        component: component.to_string(),
        message: format!("field '{field}' {}", message.into()),
    }
}

/// Reject a non-table component value with the wording every hand-written
/// decoder used.
pub fn expect_table<'a>(value: &'a Value, component: &str) -> Result<&'a acacia_binary::Table, NodeError> {
    value.as_table().ok_or_else(|| NodeError::ComponentDeserialize {
        component: component.to_string(),
        message: "expected value table".to_string(),
    })
}

impl DescriptorField for bool {
    fn descriptor_field_type() -> FieldType {
        FieldType::Bool
    }

    fn descriptor_default() -> Self {
        false
    }

    fn encode_field(&self) -> Value {
        Value::Boolean(*self)
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        value
            .as_bool()
            .ok_or_else(|| field_error(component, field, "must be a boolean"))
    }
}

impl DescriptorField for String {
    fn descriptor_field_type() -> FieldType {
        FieldType::String
    }

    fn descriptor_default() -> Self {
        String::new()
    }

    fn encode_field(&self) -> Value {
        Value::String(self.clone())
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        value
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| field_error(component, field, "must be a string"))
    }
}

impl DescriptorField for ClockId {
    fn descriptor_field_type() -> FieldType {
        FieldType::String
    }

    fn descriptor_default() -> Self {
        ClockId::GAME
    }

    fn encode_field(&self) -> Value {
        Value::String(self.as_str().to_string())
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        let Some(text) = value.as_str() else {
            return Err(field_error(component, field, "must be a clock name string"));
        };
        ClockId::new(text).map_err(|error| field_error(component, field, format!("must be a valid clock id: {error}")))
    }
}

impl DescriptorField for RoleScope {
    fn descriptor_field_type() -> FieldType {
        acacia_api_desc::enum_field_type!(
            [Self::Any, Self::Client, Self::Server]
                .map(|scope| scope.as_str().to_string())
                .to_vec()
        )
    }

    fn descriptor_default() -> Self {
        Self::Any
    }

    fn encode_field(&self) -> Value {
        Value::String(self.as_str().to_string())
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        match value.as_str() {
            Some("any") => Ok(Self::Any),
            Some("client") => Ok(Self::Client),
            Some("server") => Ok(Self::Server),
            _ => Err(field_error(component, field, "must be any, client or server")),
        }
    }
}

impl DescriptorField for AssetId {
    fn descriptor_field_type() -> FieldType {
        FieldType::AssetRef { asset_type: None }
    }

    fn descriptor_default() -> Self {
        AssetId::NIL
    }

    fn encode_field(&self) -> Value {
        Value::String(self.to_string())
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        if asset_reference_is_none(value) {
            return Ok(AssetId::NIL);
        }
        let Some(text) = value.as_str() else {
            return Err(field_error(component, field, "must be an asset id string"));
        };
        text.parse::<AssetId>()
            .map_err(|error| field_error(component, field, format!("must be a valid asset id: {error}")))
    }
}

pub fn asset_reference_is_none(value: &Value) -> bool {
    value.as_integer() == Some(0)
        || value
            .as_str()
            .is_some_and(|text| text.is_empty() || text.parse::<AssetId>().ok() == Some(AssetId::NIL))
}

/// A handle is an asset reference on the wire and in the schema: only the
/// asset id is authored, and decoding mints an unloaded handle for it, which
/// is the state the loader expects to resolve.
impl<T: Asset> DescriptorField for Handle<T> {
    fn descriptor_field_type() -> FieldType {
        AssetRef::<T>::descriptor_field_type()
    }

    fn descriptor_default() -> Self {
        Handle::new(AssetId::descriptor_default())
    }

    fn encode_field(&self) -> Value {
        self.id().encode_field()
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        AssetId::decode_field(component, field, value).map(Handle::new)
    }
}

impl<T: Asset> DescriptorField for AssetRef<T> {
    fn descriptor_field_type() -> FieldType {
        FieldType::AssetRef {
            asset_type: Some(acacia_api_desc::DescriptorRef::new(
                acacia_api_desc::DescriptorKey::new(T::TYPE_NAME).expect("an asset type name is a descriptor key"),
            )),
        }
    }

    fn descriptor_default() -> Self {
        Self::nil()
    }

    fn encode_field(&self) -> Value {
        self.id().encode_field()
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        AssetId::decode_field(component, field, value).map(Self::new)
    }
}

macro_rules! float_field {
    ($ty:ty, $field_type:expr, $encode:expr) => {
        impl DescriptorField for $ty {
            fn descriptor_field_type() -> FieldType {
                $field_type
            }

            fn descriptor_default() -> Self {
                0.0
            }

            fn encode_field(&self) -> Value {
                ($encode)(*self)
            }

            fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
                value
                    .as_float()
                    .map(|value| value as $ty)
                    .or_else(|| value.as_integer().map(|value| value as $ty))
                    .ok_or_else(|| field_error(component, field, "must be a float"))
            }
        }
    };
}

float_field!(f32, FieldType::F32, acacia_binary::f32_to_value);
float_field!(f64, FieldType::F64, Value::Float);

impl DescriptorField for [f32; 2] {
    fn descriptor_field_type() -> FieldType {
        FieldType::Vec2
    }

    fn descriptor_default() -> Self {
        [0.0, 0.0]
    }

    fn encode_field(&self) -> Value {
        Value::Array(alloc::vec![self[0].encode_field(), self[1].encode_field()])
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        let Some(items) = value.as_array() else {
            return Err(field_error(component, field, "must be a 2-element array"));
        };
        if items.len() != 2 {
            return Err(field_error(component, field, "must have 2 elements"));
        }
        Ok([
            f32::decode_field(component, field, &items[0])?,
            f32::decode_field(component, field, &items[1])?,
        ])
    }
}

/// An sRGBA color is a `[r, g, b, a]` array on the wire, and an absent one
/// is opaque white, the color that leaves what it tints unchanged.
impl DescriptorField for Color {
    fn descriptor_field_type() -> FieldType {
        FieldType::Color
    }

    fn descriptor_default() -> Self {
        Color::WHITE
    }

    fn encode_field(&self) -> Value {
        Value::Array(alloc::vec![
            self.r().encode_field(),
            self.g().encode_field(),
            self.b().encode_field(),
            self.a().encode_field(),
        ])
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        let Some(items) = value.as_array() else {
            return Err(field_error(component, field, "must be a 4-element color array"));
        };
        let [r, g, b, a] = items.as_slice() else {
            return Err(field_error(component, field, "must have 4 RGBA elements"));
        };
        Self::try_new(
            f32::decode_field(component, field, r)?,
            f32::decode_field(component, field, g)?,
            f32::decode_field(component, field, b)?,
            f32::decode_field(component, field, a)?,
        )
        .ok_or_else(|| field_error(component, field, "must have channels in 0..=1"))
    }
}

macro_rules! integer_field {
    ($ty:ty, $field_type:expr, $min:expr, $max:expr) => {
        impl DescriptorField for $ty {
            fn descriptor_field_type() -> FieldType {
                $field_type
            }

            fn descriptor_default() -> Self {
                0
            }

            fn encode_field(&self) -> Value {
                Value::Integer(*self as i64)
            }

            fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
                let raw = value
                    .as_integer()
                    .ok_or_else(|| field_error(component, field, "must be an integer"))?;
                let (min, max): (i64, i64) = ($min, $max);
                if !(min..=max).contains(&raw) {
                    return Err(field_error(
                        component,
                        field,
                        format!("must be between {min} and {max}"),
                    ));
                }
                Ok(raw as $ty)
            }
        }
    };
}

integer_field!(u8, FieldType::U8, 0, u8::MAX as i64);
integer_field!(u16, FieldType::U16, 0, u16::MAX as i64);
integer_field!(u32, FieldType::U32, 0, u32::MAX as i64);
integer_field!(i8, FieldType::I8, i8::MIN as i64, i8::MAX as i64);
integer_field!(i16, FieldType::I16, i16::MIN as i64, i16::MAX as i64);
integer_field!(i32, FieldType::I32, i32::MIN as i64, i32::MAX as i64);
integer_field!(i64, FieldType::I64, i64::MIN, i64::MAX);

impl DescriptorField for u64 {
    fn descriptor_field_type() -> FieldType {
        FieldType::U64
    }

    fn descriptor_default() -> Self {
        0
    }

    fn encode_field(&self) -> Value {
        acacia_binary::u64_to_value(*self)
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        acacia_binary::value_to_u64(value)
            .ok_or_else(|| field_error(component, field, format!("must be between 0 and {}", u64::MAX)))
    }
}

/// Authored as the window's number, the primary window by default.
impl DescriptorField for WindowId {
    fn descriptor_field_type() -> FieldType {
        FieldType::U64
    }

    fn descriptor_default() -> Self {
        Self::PRIMARY
    }

    fn encode_field(&self) -> Value {
        self.value().encode_field()
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        u64::decode_field(component, field, value).map(acacia_core::engine::window_id_from_raw)
    }
}

/// Authored as the layer's index, an integer from 0 to 255.
impl DescriptorField for SortLayer {
    fn descriptor_field_type() -> FieldType {
        u8::descriptor_field_type()
    }

    fn descriptor_default() -> Self {
        Self::default()
    }

    fn encode_field(&self) -> Value {
        self.index().encode_field()
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        u8::decode_field(component, field, value).map(Self::new)
    }
}

/// Authored as the order's value, an integer from -32768 to 32767.
impl DescriptorField for SortOrder {
    fn descriptor_field_type() -> FieldType {
        i16::descriptor_field_type()
    }

    fn descriptor_default() -> Self {
        Self::default()
    }

    fn encode_field(&self) -> Value {
        self.value().encode_field()
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        i16::decode_field(component, field, value).map(Self::new)
    }
}

/// Authored as one of `"Off"`, `"On"`, `"TwoSided"`, or `"ShadowsOnly"`.
impl DescriptorField for ShadowCastingMode {
    fn descriptor_field_type() -> FieldType {
        acacia_api_desc::enum_field_type!(alloc::vec![
            "Off".into(),
            "On".into(),
            "TwoSided".into(),
            "ShadowsOnly".into(),
        ])
    }

    fn descriptor_default() -> Self {
        Self::default()
    }

    fn encode_field(&self) -> Value {
        Value::String(self.name().into())
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        value
            .as_str()
            .and_then(Self::from_name)
            .ok_or_else(|| field_error(component, field, "must be Off, On, TwoSided, or ShadowsOnly"))
    }
}

/// Reject the legacy `CastsShadows` field key in authored component tables so
/// scenes are never loaded silently with default shadow settings.
pub fn reject_legacy_casts_shadows(component: &str, value: &Value) -> Result<(), NodeError> {
    let table = expect_table(value, component)?;
    if table.contains_key("CastsShadows") {
        return Err(field_error(
            component,
            "CastsShadows",
            concat!(
                "legacy field `CastsShadows` was removed; use `ShadowCastingMode` ",
                "(\"Off\", \"On\", \"TwoSided\", or \"ShadowsOnly\") and `ReceiveShadows`",
            ),
        ));
    }
    Ok(())
}
use alloc::format;
use alloc::string::{String, ToString};
