//! Runtime UI values, binding writes, collection records/diffs, draw kinds,
//! and command error codes.

use acacia_value::ValueShape;

use crate::ids::{UIBindingId, UICollectionFieldId};

ui_enum! {
    /// Why a DOM or presentation operation was refused.
    #[derive(serde::Serialize, serde::Deserialize)]
    pub enum UICommandError {
        /// No mounted element has that identity.
        UnknownElement = 0,
        /// The slot was reused by a later mount.
        StaleGeneration = 1,
        /// The target does not accept a value of that kind.
        WrongValueKind = 2,
        /// The property is not writable from a presentation surface.
        PropertyNotWritable = 3,
        /// The command would have mutated authored topology improperly.
        TopologyMutation = 4,
        /// The whole transaction was rejected and nothing was applied.
        TransactionRejected = 5,
        /// No property has that identifier.
        UnknownProperty = 6,
        /// The property cannot be read from a presentation surface.
        PropertyNotReadable = 7,
    }
}

ui_enum! {
    /// What one `<canvas>` draw list item paints.
    #[derive(serde::Serialize, serde::Deserialize)]
    pub enum UIDrawKind {
        /// An SVG path, filled and then stroked.
        Path = 0,
        /// A rectangle, filled and then stroked.
        Rect = 1,
        /// A run of text in the fill colour.
        Text = 2,
    }
}

ui_enum! {
    /// Which of the two collection key spellings is active.
    #[derive(serde::Serialize, serde::Deserialize)]
    pub enum UICollectionKeyKind {
        /// A stable integer key.
        Integer = 0,
        /// A stable text key.
        Text = 1,
    }
}

/// Stable identity of one record inside an authored collection.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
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
    /// Which spelling this collection key carries.
    pub const fn kind(&self) -> UICollectionKeyKind {
        match self {
            Self::Integer(_) => UICollectionKeyKind::Integer,
            Self::Text(_) => UICollectionKeyKind::Text,
        }
    }

    /// Canonical `acacia-value` shape carried by this key's spelling.
    pub const fn value_shape(&self) -> ValueShape {
        match self {
            Self::Integer(_) => ValueShape::Int,
            Self::Text(_) => ValueShape::String,
        }
    }
}

ui_enum! {
    /// Which payload a [`UIValue`] carries.
    #[derive(serde::Serialize, serde::Deserialize)]
    pub enum UIValueKind {
        /// No value.
        None = 0,
        /// A boolean.
        Boolean = 1,
        /// A signed 64-bit integer.
        Integer = 2,
        /// A finite double.
        Number = 3,
        /// UTF-8 text.
        Text = 4,
        /// Linear RGBA color.
        Color = 5,
        /// A 16-byte asset identifier.
        AssetId = 6,
        /// One collection key.
        CollectionKey = 7,
        /// An ordered list of collection keys.
        CollectionKeys = 8,
        /// A 2-component float vector.
        Vec2 = 9,
        /// A 3-component float vector.
        Vec3 = 10,
        /// A 4-component float vector.
        Vec4 = 11,
    }
}

impl UIValueKind {
    /// Canonical `acacia-value` shape when one fixed shape covers this kind.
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

/// A value for a binding slot, control input event, or collection record field.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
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
    /// Discriminant describing which variant this value holds.
    pub const fn kind(&self) -> UIValueKind {
        match self {
            Self::None => UIValueKind::None,
            Self::Boolean(_) => UIValueKind::Boolean,
            Self::Integer(_) => UIValueKind::Integer,
            Self::Number(_) => UIValueKind::Number,
            Self::Text(_) => UIValueKind::Text,
            Self::Color(_) => UIValueKind::Color,
            Self::AssetId(_) => UIValueKind::AssetId,
            Self::CollectionKey(_) => UIValueKind::CollectionKey,
            Self::CollectionKeys(_) => UIValueKind::CollectionKeys,
            Self::Vec2(_) => UIValueKind::Vec2,
            Self::Vec3(_) => UIValueKind::Vec3,
            Self::Vec4(_) => UIValueKind::Vec4,
        }
    }

    /// Canonical `acacia-value` shape carried by this value, or `None` when empty.
    pub const fn value_shape(&self) -> Option<ValueShape> {
        match self {
            Self::CollectionKey(key) => Some(key.value_shape()),
            _ => self.kind().value_shape(),
        }
    }
}

/// One binding slot write in a batch.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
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
}

/// One field of a collection record.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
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
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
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
}

/// One change of an ordered collection diff. An absent `after` targets the
/// start of the collection.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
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
