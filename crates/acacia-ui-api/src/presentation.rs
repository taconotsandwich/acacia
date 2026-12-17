//! High-level owned UI presentation records and semantic action wrapper
//! shared across Rust UI producers and editor plugins.

use crate::{
    AbiDecodeError, UIActionEvent as WireActionEvent, UIBindingId, UIBindingUpdate,
    UICollectionChange as WireCollectionChange, UICollectionChangeData, UICollectionFieldId, UICollectionFieldValue,
    UICollectionInsert, UICollectionKey as WireCollectionKey, UICollectionMove,
    UICollectionRecord as WireCollectionRecord, UICollectionUpdate, UIMessage, UIMessageWriter, UIOptionCollectionKey,
    UISliceRef, UIStringRef, UIValue as WireValue, UIValueData,
};

/// Error returned when encoding a high-level UI presentation value into a [`UIMessageWriter`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UIPresentationEncodeError {
    #[error("A presentation number must be finite")]
    NonFiniteNumber,
    #[error(transparent)]
    Abi(#[from] AbiDecodeError),
}

/// A semantic UI action and its validated wire arena, borrowed for a callback.
#[derive(Clone, Copy)]
pub struct UIActionEvent<'a> {
    pub event: WireActionEvent,
    pub message: UIMessage<'a>,
}

impl UIActionEvent<'_> {
    /// Authored element id that emitted the action, decoded from its arena.
    pub fn authored_id(&self) -> Result<&str, AbiDecodeError> {
        self.message.string(self.event.authored_id)
    }
}

/// Stable identity of one record of a collection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UICollectionKey {
    Integer(i64),
    Text(String),
}

impl From<i64> for UICollectionKey {
    fn from(value: i64) -> Self {
        Self::Integer(value)
    }
}

impl From<&str> for UICollectionKey {
    fn from(value: &str) -> Self {
        Self::Text(value.into())
    }
}

impl From<String> for UICollectionKey {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl UICollectionKey {
    /// Encodes this key into `writer`.
    pub(crate) fn write(&self, writer: &mut UIMessageWriter) -> Result<WireCollectionKey, AbiDecodeError> {
        Ok(match self {
            Self::Integer(value) => WireCollectionKey::integer(*value),
            Self::Text(value) => WireCollectionKey::text(push_str(writer, value)?),
        })
    }

    /// Encodes an optional collection key into `writer`.
    pub(crate) fn write_option(
        key: Option<&Self>,
        writer: &mut UIMessageWriter,
    ) -> Result<UIOptionCollectionKey, AbiDecodeError> {
        Ok(match key {
            Some(key) => UIOptionCollectionKey::some(key.write(writer)?),
            None => UIOptionCollectionKey::none(),
        })
    }
}

/// A value for a binding slot or a collection record field.
#[derive(Clone, Debug, PartialEq)]
pub enum UIValue {
    None,
    Boolean(bool),
    Integer(i64),
    Number(f64),
    Text(String),
    Color([f32; 4]),
    AssetId([u8; 16]),
    CollectionKey(UICollectionKey),
    CollectionKeys(Vec<UICollectionKey>),
}

impl From<bool> for UIValue {
    fn from(value: bool) -> Self {
        Self::Boolean(value)
    }
}

impl From<i64> for UIValue {
    fn from(value: i64) -> Self {
        Self::Integer(value)
    }
}

impl From<f64> for UIValue {
    fn from(value: f64) -> Self {
        Self::Number(value)
    }
}

impl From<&str> for UIValue {
    fn from(value: &str) -> Self {
        Self::Text(value.into())
    }
}

impl From<String> for UIValue {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl UIValue {
    /// Encodes this value into `writer`.
    #[doc(hidden)]
    pub fn write(&self, writer: &mut UIMessageWriter) -> Result<WireValue, UIPresentationEncodeError> {
        Ok(match self {
            Self::None => WireValue::none(),
            Self::Boolean(value) => WireValue::boolean(*value),
            Self::Integer(value) => WireValue::integer(*value),
            Self::Number(value) => WireValue::number(finite(*value)?),
            Self::Text(value) => WireValue::text(push_str(writer, value)?),
            Self::Color(value) => WireValue::color(*value),
            Self::AssetId(value) => WireValue::asset(*value),
            Self::CollectionKey(key) => WireValue::new(UIValueData::CollectionKey(key.write(writer)?)),
            Self::CollectionKeys(keys) => {
                let keys = keys
                    .iter()
                    .map(|key| key.write(writer))
                    .collect::<Result<Vec<_>, _>>()?;
                let keys = writer.push_list(&keys)?;
                WireValue::new(UIValueData::CollectionKeys(keys))
            }
        })
    }
}

/// One binding slot write in a presentation batch.
#[derive(Clone, Debug, PartialEq)]
pub struct UIBindingWrite {
    pub binding: UIBindingId,
    pub value: UIValue,
}

impl UIBindingWrite {
    /// A write to the slot an authored binding name derives.
    pub fn new(binding: &str, value: impl Into<UIValue>) -> Self {
        Self {
            binding: UIBindingId::from_name(binding),
            value: value.into(),
        }
    }

    /// Encodes this binding write into `writer`.
    #[doc(hidden)]
    pub fn write(&self, writer: &mut UIMessageWriter) -> Result<UIBindingUpdate, UIPresentationEncodeError> {
        Ok(UIBindingUpdate {
            binding: self.binding,
            value: self.value.write(writer)?,
        })
    }
}

/// One field of a collection record.
#[derive(Clone, Debug, PartialEq)]
pub struct UICollectionField {
    pub field: UICollectionFieldId,
    pub value: UIValue,
}

impl UICollectionField {
    /// The field an authored field name derives.
    pub fn new(field: &str, value: impl Into<UIValue>) -> Self {
        Self {
            field: UICollectionFieldId::from_name(field),
            value: value.into(),
        }
    }
}

/// One record of a collection. `parent` names its parent in a tree-shaped
/// collection.
#[derive(Clone, Debug, PartialEq)]
pub struct UICollectionRecord {
    pub key: UICollectionKey,
    pub parent: Option<UICollectionKey>,
    pub fields: Vec<UICollectionField>,
}

impl UICollectionRecord {
    /// Creates a root collection record with `key` and `fields`.
    pub fn new(key: impl Into<UICollectionKey>, fields: Vec<UICollectionField>) -> Self {
        Self {
            key: key.into(),
            parent: None,
            fields,
        }
    }

    /// Encodes this record into `writer`.
    #[doc(hidden)]
    pub fn write(&self, writer: &mut UIMessageWriter) -> Result<WireCollectionRecord, UIPresentationEncodeError> {
        Ok(WireCollectionRecord {
            key: self.key.write(writer)?,
            parent: UICollectionKey::write_option(self.parent.as_ref(), writer)?,
            fields: write_fields(&self.fields, writer)?,
        })
    }
}

/// One change of an ordered collection diff. An absent `after` targets the
/// start of the collection.
#[derive(Clone, Debug, PartialEq)]
pub enum UICollectionChange {
    Insert {
        record: UICollectionRecord,
        after: Option<UICollectionKey>,
    },
    Update {
        key: UICollectionKey,
        fields: Vec<UICollectionField>,
    },
    Move {
        key: UICollectionKey,
        after: Option<UICollectionKey>,
    },
    Remove(UICollectionKey),
    Clear,
}

impl UICollectionChange {
    /// Encodes this change into `writer`.
    #[doc(hidden)]
    pub fn write(&self, writer: &mut UIMessageWriter) -> Result<WireCollectionChange, UIPresentationEncodeError> {
        Ok(WireCollectionChange::new(match self {
            Self::Insert { record, after } => UICollectionChangeData::Insert(UICollectionInsert {
                after_key: UICollectionKey::write_option(after.as_ref(), writer)?,
                record: record.write(writer)?,
            }),
            Self::Update { key, fields } => UICollectionChangeData::Update(UICollectionUpdate {
                key: key.write(writer)?,
                fields: write_fields(fields, writer)?,
            }),
            Self::Move { key, after } => UICollectionChangeData::Move(UICollectionMove {
                key: key.write(writer)?,
                after_key: UICollectionKey::write_option(after.as_ref(), writer)?,
            }),
            Self::Remove(key) => UICollectionChangeData::Remove(key.write(writer)?),
            Self::Clear => UICollectionChangeData::Clear,
        }))
    }
}

fn write_fields(
    fields: &[UICollectionField],
    writer: &mut UIMessageWriter,
) -> Result<UISliceRef<UICollectionFieldValue>, UIPresentationEncodeError> {
    let fields = fields
        .iter()
        .map(|field| {
            Ok(UICollectionFieldValue {
                field: field.field,
                value: field.value.write(writer)?,
            })
        })
        .collect::<Result<Vec<_>, UIPresentationEncodeError>>()?;
    Ok(writer.push_list(&fields)?)
}

/// Pushes a UTF-8 string into `writer`.
pub fn push_str(writer: &mut UIMessageWriter, text: &str) -> Result<UIStringRef, AbiDecodeError> {
    writer.push_str(text)
}

fn finite(value: f64) -> Result<f64, UIPresentationEncodeError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(UIPresentationEncodeError::NonFiniteNumber)
    }
}
