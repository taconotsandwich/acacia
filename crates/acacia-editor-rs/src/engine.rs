//! Cross-crate engine plumbing for `acacia-editor-rs`.
//!
//! Never re-exported through the `acacia` facade; editor plugins and game
//! scripts see only `crate::script`.

use serde_json::Value;

use crate::{EditorEvent, EditorEventKind};

/// Inspect the raw JSON payload carried by an [`EditorEvent`].
pub fn editor_event_data(event: &EditorEvent) -> &Value {
    &event.data
}

/// Construct an [`EditorEvent`] from its kind and raw JSON payload.
pub fn new_editor_event(kind: EditorEventKind, data: Value) -> EditorEvent {
    EditorEvent { kind, data }
}

/// Replace the draw list of an editor `<canvas>` [`Element`](crate::Element).
#[cfg(feature = "plugin")]
pub fn replace_element_draw_list(
    element: &crate::Element,
    items: Vec<crate::native::EditorDrawItem>,
) -> Result<bool, crate::EditorDomError> {
    element.replace_draw_list_inner(items)
}

/// Seal supertrait for [`InspectorValue`](crate::InspectorValue), keeping
/// JSON deserialization behind the engine module.
#[cfg(feature = "plugin")]
pub trait InspectorValueSeal: Sized {
    fn from_inspector_json(value: Value) -> Result<Self, serde_json::Error>;
}

/// Seal supertrait for [`InspectorWriteValue`](crate::InspectorWriteValue),
/// keeping JSON serialization behind the engine module.
#[cfg(feature = "plugin")]
pub trait InspectorWriteValueSeal {
    fn to_inspector_json(&self) -> Result<Value, serde_json::Error>;
}

#[cfg(feature = "plugin")]
macro_rules! impl_inspector_scalar {
    ($($ty:ty),* $(,)?) => {
        $(
            impl InspectorValueSeal for $ty {
                fn from_inspector_json(value: Value) -> Result<Self, serde_json::Error> {
                    serde_json::from_value(value)
                }
            }

            impl crate::InspectorValue for $ty {}

            impl InspectorWriteValueSeal for $ty {
                fn to_inspector_json(&self) -> Result<Value, serde_json::Error> {
                    serde_json::to_value(self)
                }
            }

            impl crate::InspectorWriteValue for $ty {}
        )*
    };
}

#[cfg(feature = "plugin")]
impl_inspector_scalar!(
    bool,
    i8,
    i16,
    i32,
    i64,
    isize,
    u8,
    u16,
    u32,
    u64,
    usize,
    f32,
    f64,
    String,
    glam::Vec2,
    glam::Vec3,
    glam::Vec4,
    glam::Quat,
    crate::PropertyValue,
    acacia_value::Value,
);

#[cfg(feature = "plugin")]
impl InspectorValueSeal for acacia_core::Color {
    fn from_inspector_json(value: Value) -> Result<Self, serde_json::Error> {
        let items: Vec<f32> = serde_json::from_value(value)?;
        if !(3..=4).contains(&items.len()) {
            return Err(serde::de::Error::invalid_length(
                items.len(),
                &"a 3- or 4-element color array",
            ));
        }
        if !items.iter().all(|channel| channel.is_finite()) {
            return Err(serde::de::Error::custom("color channels must be finite numbers"));
        }
        Ok(Self::new(
            items[0],
            items[1],
            items[2],
            items.get(3).copied().unwrap_or(1.0),
        ))
    }
}

#[cfg(feature = "plugin")]
impl crate::InspectorValue for acacia_core::Color {}

#[cfg(feature = "plugin")]
impl InspectorWriteValueSeal for acacia_core::Color {
    fn to_inspector_json(&self) -> Result<Value, serde_json::Error> {
        let channels = [self.r(), self.g(), self.b(), self.a()];
        if !channels.iter().all(|channel| channel.is_finite()) {
            return Err(serde::ser::Error::custom("color channels must be finite numbers"));
        }
        serde_json::to_value(channels)
    }
}

#[cfg(feature = "plugin")]
impl crate::InspectorWriteValue for acacia_core::Color {}

#[cfg(feature = "plugin")]
impl InspectorWriteValueSeal for str {
    fn to_inspector_json(&self) -> Result<Value, serde_json::Error> {
        serde_json::to_value(self)
    }
}

#[cfg(feature = "plugin")]
impl crate::InspectorWriteValue for str {}

#[cfg(feature = "plugin")]
impl<T: InspectorWriteValueSeal + ?Sized> InspectorWriteValueSeal for &T {
    fn to_inspector_json(&self) -> Result<Value, serde_json::Error> {
        (**self).to_inspector_json()
    }
}

#[cfg(feature = "plugin")]
impl<T: crate::InspectorWriteValue + ?Sized> crate::InspectorWriteValue for &T {}

#[cfg(feature = "plugin")]
impl<T: InspectorValueSeal> InspectorValueSeal for Option<T> {
    fn from_inspector_json(value: Value) -> Result<Self, serde_json::Error> {
        match value {
            Value::Null => Ok(None),
            other => T::from_inspector_json(other).map(Some),
        }
    }
}

#[cfg(feature = "plugin")]
impl<T: crate::InspectorValue> crate::InspectorValue for Option<T> {}

#[cfg(feature = "plugin")]
impl<T: InspectorWriteValueSeal> InspectorWriteValueSeal for Option<T> {
    fn to_inspector_json(&self) -> Result<Value, serde_json::Error> {
        match self {
            Some(inner) => inner.to_inspector_json(),
            None => Ok(Value::Null),
        }
    }
}

#[cfg(feature = "plugin")]
impl<T: crate::InspectorWriteValue> crate::InspectorWriteValue for Option<T> {}

#[cfg(feature = "plugin")]
impl<T: InspectorValueSeal> InspectorValueSeal for Vec<T> {
    fn from_inspector_json(value: Value) -> Result<Self, serde_json::Error> {
        let items: Vec<Value> = serde_json::from_value(value)?;
        items.into_iter().map(T::from_inspector_json).collect()
    }
}

#[cfg(feature = "plugin")]
impl<T: crate::InspectorValue> crate::InspectorValue for Vec<T> {}

#[cfg(feature = "plugin")]
impl<T: InspectorWriteValueSeal> InspectorWriteValueSeal for Vec<T> {
    fn to_inspector_json(&self) -> Result<Value, serde_json::Error> {
        self.iter()
            .map(T::to_inspector_json)
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array)
    }
}

#[cfg(feature = "plugin")]
impl<T: crate::InspectorWriteValue> crate::InspectorWriteValue for Vec<T> {}

#[cfg(feature = "plugin")]
impl<T: InspectorWriteValueSeal> InspectorWriteValueSeal for [T] {
    fn to_inspector_json(&self) -> Result<Value, serde_json::Error> {
        self.iter()
            .map(T::to_inspector_json)
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array)
    }
}

#[cfg(feature = "plugin")]
impl<T: crate::InspectorWriteValue> crate::InspectorWriteValue for [T] {}

#[cfg(feature = "plugin")]
impl<T: InspectorValueSeal, const N: usize> InspectorValueSeal for [T; N] {
    fn from_inspector_json(value: Value) -> Result<Self, serde_json::Error> {
        let items: Vec<Value> = serde_json::from_value(value)?;
        if items.len() != N {
            return Err(serde::de::Error::invalid_length(items.len(), &"fixed-size array"));
        }
        let converted: Vec<T> = items
            .into_iter()
            .map(T::from_inspector_json)
            .collect::<Result<Vec<_>, _>>()?;
        converted
            .try_into()
            .map_err(|_| serde::de::Error::custom("array length mismatch"))
    }
}

#[cfg(feature = "plugin")]
impl<T: crate::InspectorValue, const N: usize> crate::InspectorValue for [T; N] {}

#[cfg(feature = "plugin")]
impl<T: InspectorWriteValueSeal, const N: usize> InspectorWriteValueSeal for [T; N] {
    fn to_inspector_json(&self) -> Result<Value, serde_json::Error> {
        self.iter()
            .map(T::to_inspector_json)
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array)
    }
}

#[cfg(feature = "plugin")]
impl<T: crate::InspectorWriteValue, const N: usize> crate::InspectorWriteValue for [T; N] {}
