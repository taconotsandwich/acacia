//! What a window hands to a presentation write. The ABI records refer into the
//! arena of a message that does not exist until the command is built, so these
//! own their text and write themselves into that arena when it does.

use acacia_ui_api::{
    UiBindingId, UiBindingUpdate, UiBool, UiCollectionChange, UiCollectionChangeData,
    UiCollectionFieldId, UiCollectionFieldValue, UiCollectionInsert, UiCollectionKey,
    UiCollectionMove, UiCollectionRecord, UiCollectionUpdate, UiKeywordId, UiLengthPercentage,
    UiMessageWriter, UiOptionCollectionKey, UiPropertyValue, UiPropertyValueData, UiValue,
    UiValueData,
};

/// Stable identity of one record of a collection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CollectionKey {
    Integer(i64),
    Text(String),
}

impl From<i64> for CollectionKey {
    fn from(value: i64) -> Self {
        Self::Integer(value)
    }
}

impl From<&str> for CollectionKey {
    fn from(value: &str) -> Self {
        Self::Text(value.into())
    }
}

impl From<String> for CollectionKey {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl CollectionKey {
    fn write(&self, writer: &mut UiMessageWriter) -> Result<UiCollectionKey, String> {
        Ok(match self {
            Self::Integer(value) => UiCollectionKey::integer(*value),
            Self::Text(value) => UiCollectionKey::text(push_str(writer, value)?),
        })
    }

    fn write_option(
        key: Option<&Self>,
        writer: &mut UiMessageWriter,
    ) -> Result<UiOptionCollectionKey, String> {
        Ok(match key {
            Some(key) => UiOptionCollectionKey::some(key.write(writer)?),
            None => UiOptionCollectionKey::none(),
        })
    }
}

/// A value for a binding slot or a record field.
#[derive(Clone, Debug, PartialEq)]
pub enum PresentationValue {
    None,
    Boolean(bool),
    Integer(i64),
    Number(f64),
    Text(String),
    Color([f32; 4]),
    Asset([u8; 16]),
    Key(CollectionKey),
    Keys(Vec<CollectionKey>),
}

impl From<bool> for PresentationValue {
    fn from(value: bool) -> Self {
        Self::Boolean(value)
    }
}

impl From<i64> for PresentationValue {
    fn from(value: i64) -> Self {
        Self::Integer(value)
    }
}

impl From<f64> for PresentationValue {
    fn from(value: f64) -> Self {
        Self::Number(value)
    }
}

impl From<&str> for PresentationValue {
    fn from(value: &str) -> Self {
        Self::Text(value.into())
    }
}

impl From<String> for PresentationValue {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl PresentationValue {
    pub(super) fn write(&self, writer: &mut UiMessageWriter) -> Result<UiValue, String> {
        Ok(match self {
            Self::None => UiValue::none(),
            Self::Boolean(value) => UiValue::boolean(*value),
            Self::Integer(value) => UiValue::integer(*value),
            Self::Number(value) => UiValue::number(finite(*value)?),
            Self::Text(value) => UiValue::text(push_str(writer, value)?),
            Self::Color(value) => UiValue::color(*value),
            Self::Asset(value) => UiValue::asset(*value),
            Self::Key(key) => UiValue::new(UiValueData::CollectionKey(key.write(writer)?)),
            Self::Keys(keys) => {
                let keys = keys
                    .iter()
                    .map(|key| key.write(writer))
                    .collect::<Result<Vec<_>, _>>()?;
                let keys = writer.push_list(&keys).map_err(|error| error.to_string())?;
                UiValue::new(UiValueData::CollectionKeys(keys))
            }
        })
    }
}

/// A typed value for one property, a style longhand or element state. A
/// property that does not take this kind refuses the write; nothing here is
/// parsed as CSS.
#[derive(Clone, Debug, PartialEq)]
pub enum StyleValue {
    Keyword(UiKeywordId),
    Boolean(bool),
    Integer(i64),
    Number(f64),
    Pixels(f32),
    Percent(f32),
    Color([f32; 4]),
    Text(String),
}

impl StyleValue {
    pub(super) fn write(&self, writer: &mut UiMessageWriter) -> Result<UiPropertyValue, String> {
        Ok(UiPropertyValue::new(match self {
            Self::Keyword(value) => UiPropertyValueData::Keyword(*value),
            Self::Boolean(value) => UiPropertyValueData::Boolean(UiBool::new(*value)),
            Self::Integer(value) => UiPropertyValueData::Integer(*value),
            Self::Number(value) => UiPropertyValueData::Number(finite(*value)?),
            Self::Pixels(value) => UiPropertyValueData::LengthPercentage(UiLengthPercentage::px(
                finite(f64::from(*value))? as f32,
            )),
            Self::Percent(value) => UiPropertyValueData::LengthPercentage(
                UiLengthPercentage::percent(finite(f64::from(*value))? as f32),
            ),
            Self::Color(value) => UiPropertyValueData::Color(*value),
            Self::Text(value) => UiPropertyValueData::String(push_str(writer, value)?),
        }))
    }
}

/// One write of [`UiPresentation::apply_bindings`](super::UiPresentation::apply_bindings).
#[derive(Clone, Debug, PartialEq)]
pub struct BindingWrite {
    pub binding: UiBindingId,
    pub value: PresentationValue,
}

impl BindingWrite {
    /// A write to the slot an authored binding name derives.
    pub fn new(binding: &str, value: impl Into<PresentationValue>) -> Self {
        Self {
            binding: UiBindingId::from_name(binding),
            value: value.into(),
        }
    }

    pub(super) fn write(&self, writer: &mut UiMessageWriter) -> Result<UiBindingUpdate, String> {
        Ok(UiBindingUpdate {
            binding: self.binding,
            value: self.value.write(writer)?,
        })
    }
}

/// One field of a collection record.
#[derive(Clone, Debug, PartialEq)]
pub struct CollectionField {
    pub field: UiCollectionFieldId,
    pub value: PresentationValue,
}

impl CollectionField {
    /// The field an authored field name derives.
    pub fn new(field: &str, value: impl Into<PresentationValue>) -> Self {
        Self {
            field: UiCollectionFieldId::from_name(field),
            value: value.into(),
        }
    }
}

/// One record of a collection. `parent` names its parent in a tree-shaped
/// collection.
#[derive(Clone, Debug, PartialEq)]
pub struct CollectionRecord {
    pub key: CollectionKey,
    pub parent: Option<CollectionKey>,
    pub fields: Vec<CollectionField>,
}

impl CollectionRecord {
    pub fn new(key: impl Into<CollectionKey>, fields: Vec<CollectionField>) -> Self {
        Self {
            key: key.into(),
            parent: None,
            fields,
        }
    }

    pub(super) fn write(&self, writer: &mut UiMessageWriter) -> Result<UiCollectionRecord, String> {
        Ok(UiCollectionRecord {
            key: self.key.write(writer)?,
            parent: CollectionKey::write_option(self.parent.as_ref(), writer)?,
            fields: write_fields(&self.fields, writer)?,
        })
    }
}

/// One change of an ordered collection diff. The whole diff validates before
/// any of it applies. An absent `after` means the start of the collection.
#[derive(Clone, Debug, PartialEq)]
pub enum CollectionChange {
    Insert {
        record: CollectionRecord,
        after: Option<CollectionKey>,
    },
    Update {
        key: CollectionKey,
        fields: Vec<CollectionField>,
    },
    Move {
        key: CollectionKey,
        after: Option<CollectionKey>,
    },
    Remove(CollectionKey),
    Clear,
}

impl CollectionChange {
    pub(super) fn write(&self, writer: &mut UiMessageWriter) -> Result<UiCollectionChange, String> {
        Ok(UiCollectionChange::new(match self {
            Self::Insert { record, after } => UiCollectionChangeData::Insert(UiCollectionInsert {
                after_key: CollectionKey::write_option(after.as_ref(), writer)?,
                record: record.write(writer)?,
            }),
            Self::Update { key, fields } => UiCollectionChangeData::Update(UiCollectionUpdate {
                key: key.write(writer)?,
                fields: write_fields(fields, writer)?,
            }),
            Self::Move { key, after } => UiCollectionChangeData::Move(UiCollectionMove {
                key: key.write(writer)?,
                after_key: CollectionKey::write_option(after.as_ref(), writer)?,
            }),
            Self::Remove(key) => UiCollectionChangeData::Remove(key.write(writer)?),
            Self::Clear => UiCollectionChangeData::Clear,
        }))
    }
}

fn write_fields(
    fields: &[CollectionField],
    writer: &mut UiMessageWriter,
) -> Result<acacia_ui_api::UiSliceRef<UiCollectionFieldValue>, String> {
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

pub(super) fn push_str(
    writer: &mut UiMessageWriter,
    text: &str,
) -> Result<acacia_ui_api::UiStringRef, String> {
    writer.push_str(text).map_err(|error| error.to_string())
}

/// The ABI carries finite numbers only, so a window's NaN stops at the window.
fn finite(value: f64) -> Result<f64, String> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err("A presentation number must be finite".into())
    }
}
