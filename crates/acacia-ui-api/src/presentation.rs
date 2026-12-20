//! High-level owned UI presentation records shared across Rust UI producers
//! and editor plugins.

use crate::abi::AbiType;
use crate::{
    AbiDecodeError, UIBindingId, UIBindingUpdate, UICollectionChange as WireCollectionChange, UICollectionChangeData,
    UICollectionFieldId, UICollectionFieldValue, UICollectionInsert, UICollectionKey as WireCollectionKey,
    UICollectionKeyKind, UICollectionMove, UICollectionRecord as WireCollectionRecord, UICollectionUpdate,
    UIMessageWriter, UIOptionCollectionKey, UISliceRef, UIStringRef, UIValue as WireValue, UIValueData,
};

/// Error returned when encoding a high-level UI presentation value into a [`UIMessageWriter`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UIPresentationEncodeError {
    #[error("A presentation number must be finite")]
    NonFiniteNumber,
    #[error(transparent)]
    Abi(#[from] AbiDecodeError),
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
    /// Decodes a wire collection key against its trailing local arena.
    pub(crate) fn from_wire(key: WireCollectionKey, arena: &[u8]) -> Result<Self, AbiDecodeError> {
        Ok(match key.kind {
            UICollectionKeyKind::Integer => Self::Integer(key.integer),
            UICollectionKeyKind::Text => Self::Text(crate::web_event::read_arena_str(arena, key.text)?.to_owned()),
        })
    }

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
    Vec2([f32; 2]),
    Vec3([f32; 3]),
    Vec4([f32; 4]),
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
    /// Decodes a wire value against its trailing local arena.
    pub(crate) fn from_wire(value: WireValue, arena: &[u8]) -> Result<Self, AbiDecodeError> {
        Ok(match value.data()? {
            UIValueData::None => Self::None,
            UIValueData::Boolean(v) => Self::Boolean(v.get()),
            UIValueData::Integer(v) => Self::Integer(v),
            UIValueData::Number(v) => Self::Number(v),
            UIValueData::Text(text) => Self::Text(crate::web_event::read_arena_str(arena, text)?.to_owned()),
            UIValueData::Color(c) => Self::Color(c),
            UIValueData::AssetId(id) => Self::AssetId(id),
            UIValueData::CollectionKey(key) => Self::CollectionKey(UICollectionKey::from_wire(key, arena)?),
            UIValueData::CollectionKeys(keys) => {
                if keys.is_empty() {
                    Self::CollectionKeys(Vec::new())
                } else {
                    let size = <WireCollectionKey as AbiType>::ABI_SIZE;
                    let mut out = Vec::with_capacity(keys.count() as usize);
                    for index in 0..keys.count() {
                        let offset = keys
                            .offset()
                            .checked_add(index.checked_mul(size).ok_or(AbiDecodeError::ArenaOutOfBounds {
                                what: "collection keys",
                                offset: keys.offset(),
                                len: size,
                            })?)
                            .ok_or(AbiDecodeError::ArenaOutOfBounds {
                                what: "collection keys",
                                offset: keys.offset(),
                                len: size,
                            })?;
                        let start = offset as usize;
                        let end = start
                            .checked_add(size as usize)
                            .ok_or(AbiDecodeError::ArenaOutOfBounds {
                                what: "collection keys",
                                offset,
                                len: size,
                            })?;
                        let bytes = arena.get(start..end).ok_or(AbiDecodeError::ArenaOutOfBounds {
                            what: "collection keys",
                            offset,
                            len: size,
                        })?;
                        let wire_key = WireCollectionKey::abi_read(bytes)?;
                        out.push(UICollectionKey::from_wire(wire_key, arena)?);
                    }
                    Self::CollectionKeys(out)
                }
            }
            UIValueData::Vec2(v) => Self::Vec2(v),
            UIValueData::Vec3(v) => Self::Vec3(v),
            UIValueData::Vec4(v) => Self::Vec4(v),
        })
    }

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
            Self::Vec2(v) => WireValue::new(UIValueData::Vec2(*v)),
            Self::Vec3(v) => WireValue::new(UIValueData::Vec3(*v)),
            Self::Vec4(v) => WireValue::new(UIValueData::Vec4(*v)),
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
