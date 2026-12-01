//! High-level owned UI presentation records and semantic action wrapper
//! shared across Rust UI producers and editor plugins.

use crate::{
    UiActionEvent as WireActionEvent, UiBindingId, UiBindingUpdate, UiBool, UiCollectionChange as WireCollectionChange,
    UiCollectionChangeData, UiCollectionFieldId, UiCollectionFieldValue, UiCollectionInsert,
    UiCollectionKey as WireCollectionKey, UiCollectionMove, UiCollectionRecord as WireCollectionRecord,
    UiCollectionUpdate, UiKeywordId, UiLengthPercentage, UiMessage, UiMessageWriter, UiOptionCollectionKey,
    UiPropertyValue as WirePropertyValue, UiPropertyValueData, UiSliceRef, UiStringRef, UiValue as WireValue,
    UiValueData,
};

/// A semantic UI action and its validated wire arena, borrowed for a callback.
#[derive(Clone, Copy)]
pub struct UiActionEvent<'a> {
    pub event: WireActionEvent,
    pub message: UiMessage<'a>,
}

impl UiActionEvent<'_> {
    /// Authored element id that emitted the action, decoded from its arena.
    pub fn authored_id(&self) -> Result<&str, String> {
        self.message
            .string(self.event.authored_id)
            .map_err(|error| error.to_string())
    }
}

/// Stable identity of one record of a collection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiCollectionKey {
    Integer(i64),
    Text(String),
}

impl From<i64> for UiCollectionKey {
    fn from(value: i64) -> Self {
        Self::Integer(value)
    }
}

impl From<&str> for UiCollectionKey {
    fn from(value: &str) -> Self {
        Self::Text(value.into())
    }
}

impl From<String> for UiCollectionKey {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl UiCollectionKey {
    /// Encodes this key into `writer`.
    pub fn write(&self, writer: &mut UiMessageWriter) -> Result<WireCollectionKey, String> {
        Ok(match self {
            Self::Integer(value) => WireCollectionKey::integer(*value),
            Self::Text(value) => WireCollectionKey::text(push_str(writer, value)?),
        })
    }

    /// Encodes an optional collection key into `writer`.
    pub fn write_option(key: Option<&Self>, writer: &mut UiMessageWriter) -> Result<UiOptionCollectionKey, String> {
        Ok(match key {
            Some(key) => UiOptionCollectionKey::some(key.write(writer)?),
            None => UiOptionCollectionKey::none(),
        })
    }
}

/// A value for a binding slot or a collection record field.
#[derive(Clone, Debug, PartialEq)]
pub enum UiValue {
    None,
    Boolean(bool),
    Integer(i64),
    Number(f64),
    Text(String),
    Color([f32; 4]),
    Asset([u8; 16]),
    Key(UiCollectionKey),
    Keys(Vec<UiCollectionKey>),
}

impl From<bool> for UiValue {
    fn from(value: bool) -> Self {
        Self::Boolean(value)
    }
}

impl From<i64> for UiValue {
    fn from(value: i64) -> Self {
        Self::Integer(value)
    }
}

impl From<f64> for UiValue {
    fn from(value: f64) -> Self {
        Self::Number(value)
    }
}

impl From<&str> for UiValue {
    fn from(value: &str) -> Self {
        Self::Text(value.into())
    }
}

impl From<String> for UiValue {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl UiValue {
    /// Encodes this value into `writer`.
    pub fn write(&self, writer: &mut UiMessageWriter) -> Result<WireValue, String> {
        Ok(match self {
            Self::None => WireValue::none(),
            Self::Boolean(value) => WireValue::boolean(*value),
            Self::Integer(value) => WireValue::integer(*value),
            Self::Number(value) => WireValue::number(finite(*value)?),
            Self::Text(value) => WireValue::text(push_str(writer, value)?),
            Self::Color(value) => WireValue::color(*value),
            Self::Asset(value) => WireValue::asset(*value),
            Self::Key(key) => WireValue::new(UiValueData::CollectionKey(key.write(writer)?)),
            Self::Keys(keys) => {
                let keys = keys
                    .iter()
                    .map(|key| key.write(writer))
                    .collect::<Result<Vec<_>, _>>()?;
                let keys = writer.push_list(&keys).map_err(|error| error.to_string())?;
                WireValue::new(UiValueData::CollectionKeys(keys))
            }
        })
    }
}

/// A typed value for one property, a style longhand or element state.
#[derive(Clone, Debug, PartialEq)]
pub enum UiPropertyValue {
    Keyword(UiKeywordId),
    Boolean(bool),
    Integer(i64),
    Number(f64),
    Pixels(f32),
    Percent(f32),
    Color([f32; 4]),
    Text(String),
}

impl UiPropertyValue {
    /// Encodes this property value into `writer`.
    pub fn write(&self, writer: &mut UiMessageWriter) -> Result<WirePropertyValue, String> {
        Ok(WirePropertyValue::new(match self {
            Self::Keyword(value) => UiPropertyValueData::Keyword(*value),
            Self::Boolean(value) => UiPropertyValueData::Boolean(UiBool::new(*value)),
            Self::Integer(value) => UiPropertyValueData::Integer(*value),
            Self::Number(value) => UiPropertyValueData::Number(finite(*value)?),
            Self::Pixels(value) => {
                UiPropertyValueData::LengthPercentage(UiLengthPercentage::px(finite(f64::from(*value))? as f32))
            }
            Self::Percent(value) => {
                UiPropertyValueData::LengthPercentage(UiLengthPercentage::percent(finite(f64::from(*value))? as f32))
            }
            Self::Color(value) => UiPropertyValueData::Color(*value),
            Self::Text(value) => UiPropertyValueData::String(push_str(writer, value)?),
        }))
    }
}

/// One binding slot write in a presentation batch.
#[derive(Clone, Debug, PartialEq)]
pub struct UiBindingWrite {
    pub binding: UiBindingId,
    pub value: UiValue,
}

impl UiBindingWrite {
    /// A write to the slot an authored binding name derives.
    pub fn new(binding: &str, value: impl Into<UiValue>) -> Self {
        Self {
            binding: UiBindingId::from_name(binding),
            value: value.into(),
        }
    }

    /// Encodes this binding write into `writer`.
    pub fn write(&self, writer: &mut UiMessageWriter) -> Result<UiBindingUpdate, String> {
        Ok(UiBindingUpdate {
            binding: self.binding,
            value: self.value.write(writer)?,
        })
    }
}

/// One field of a collection record.
#[derive(Clone, Debug, PartialEq)]
pub struct UiCollectionField {
    pub field: UiCollectionFieldId,
    pub value: UiValue,
}

impl UiCollectionField {
    /// The field an authored field name derives.
    pub fn new(field: &str, value: impl Into<UiValue>) -> Self {
        Self {
            field: UiCollectionFieldId::from_name(field),
            value: value.into(),
        }
    }
}

/// One record of a collection. `parent` names its parent in a tree-shaped
/// collection.
#[derive(Clone, Debug, PartialEq)]
pub struct UiCollectionRecord {
    pub key: UiCollectionKey,
    pub parent: Option<UiCollectionKey>,
    pub fields: Vec<UiCollectionField>,
}

impl UiCollectionRecord {
    /// Creates a root collection record with `key` and `fields`.
    pub fn new(key: impl Into<UiCollectionKey>, fields: Vec<UiCollectionField>) -> Self {
        Self {
            key: key.into(),
            parent: None,
            fields,
        }
    }

    /// Encodes this record into `writer`.
    pub fn write(&self, writer: &mut UiMessageWriter) -> Result<WireCollectionRecord, String> {
        Ok(WireCollectionRecord {
            key: self.key.write(writer)?,
            parent: UiCollectionKey::write_option(self.parent.as_ref(), writer)?,
            fields: write_fields(&self.fields, writer)?,
        })
    }
}

/// One change of an ordered collection diff. An absent `after` targets the
/// start of the collection.
#[derive(Clone, Debug, PartialEq)]
pub enum UiCollectionChange {
    Insert {
        record: UiCollectionRecord,
        after: Option<UiCollectionKey>,
    },
    Update {
        key: UiCollectionKey,
        fields: Vec<UiCollectionField>,
    },
    Move {
        key: UiCollectionKey,
        after: Option<UiCollectionKey>,
    },
    Remove(UiCollectionKey),
    Clear,
}

impl UiCollectionChange {
    /// Encodes this change into `writer`.
    pub fn write(&self, writer: &mut UiMessageWriter) -> Result<WireCollectionChange, String> {
        Ok(WireCollectionChange::new(match self {
            Self::Insert { record, after } => UiCollectionChangeData::Insert(UiCollectionInsert {
                after_key: UiCollectionKey::write_option(after.as_ref(), writer)?,
                record: record.write(writer)?,
            }),
            Self::Update { key, fields } => UiCollectionChangeData::Update(UiCollectionUpdate {
                key: key.write(writer)?,
                fields: write_fields(fields, writer)?,
            }),
            Self::Move { key, after } => UiCollectionChangeData::Move(UiCollectionMove {
                key: key.write(writer)?,
                after_key: UiCollectionKey::write_option(after.as_ref(), writer)?,
            }),
            Self::Remove(key) => UiCollectionChangeData::Remove(key.write(writer)?),
            Self::Clear => UiCollectionChangeData::Clear,
        }))
    }
}

fn write_fields(
    fields: &[UiCollectionField],
    writer: &mut UiMessageWriter,
) -> Result<UiSliceRef<UiCollectionFieldValue>, String> {
    let fields = fields
        .iter()
        .map(|field| {
            Ok(UiCollectionFieldValue {
                field: field.field,
                value: field.value.write(writer)?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    writer.push_list(&fields).map_err(|error| error.to_string())
}

/// Pushes a UTF-8 string into `writer` with stringified errors for presentation callers.
pub fn push_str(writer: &mut UiMessageWriter, text: &str) -> Result<UiStringRef, String> {
    writer.push_str(text).map_err(|error| error.to_string())
}

fn finite(value: f64) -> Result<f64, String> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err("A presentation number must be finite".into())
    }
}
