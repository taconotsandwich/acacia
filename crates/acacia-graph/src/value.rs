use std::collections::BTreeMap;

use acacia_api_desc::{DescriptorKey, DescriptorRef};
use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

use crate::{GraphId, NodeId, VariableId};

pub type PropertyMap = BTreeMap<DescriptorKey, GraphValue>;
pub type OpaqueTable = BTreeMap<String, toml::Value>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphAssetValue {
    pub asset: AssetId,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::descriptor::optional_descriptor_ref_serde"
    )]
    pub expected: Option<DescriptorRef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphListValue {
    #[serde(with = "crate::descriptor::descriptor_ref_serde")]
    pub element_type: DescriptorRef,
    #[serde(default)]
    pub values: Vec<GraphValue>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphMapValue {
    #[serde(with = "crate::descriptor::descriptor_ref_serde")]
    pub value_type: DescriptorRef,
    #[serde(default)]
    pub values: BTreeMap<String, GraphValue>,
}

/// Typed property/default values stored by graph sources.
///
/// The explicit `kind` tag keeps the TOML representation stable and prevents
/// ambiguous decoding (for example, a color and a generic four-vector have the
/// same primitive shape).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum GraphValue {
    Bool(bool),
    I64(i64),
    U64(u64),
    F64(f64),
    String(String),
    Enum(DescriptorKey),
    Flags(Vec<DescriptorKey>),
    Vec2([f64; 2]),
    Vec3([f64; 3]),
    Vec4([f64; 4]),
    Color([f64; 4]),
    Rect([f64; 4]),
    Asset(GraphAssetValue),
    Graph(GraphId),
    Node(NodeId),
    Variable(VariableId),
    List(GraphListValue),
    Map(GraphMapValue),
    /// Forward-compatible value owned by a missing/newer package.
    Opaque(toml::Value),
}

impl GraphValue {
    /// Whether this value names another element rather than holding data.
    pub fn is_reference(&self) -> bool {
        matches!(
            self,
            Self::Asset(_) | Self::Graph(_) | Self::Node(_) | Self::Variable(_)
        )
    }

    /// Whether this is a reference that names nothing.
    pub fn is_nil_reference(&self) -> bool {
        match self {
            Self::Asset(value) => value.asset == AssetId::NIL,
            Self::Graph(id) => id.is_nil(),
            Self::Node(id) => id.is_nil(),
            Self::Variable(id) => id.is_nil(),
            _ => false,
        }
    }

    pub fn is_finite(&self) -> bool {
        match self {
            Self::F64(value) => value.is_finite(),
            Self::Vec2(value) => value.iter().all(|item| item.is_finite()),
            Self::Vec3(value) => value.iter().all(|item| item.is_finite()),
            Self::Vec4(value) | Self::Color(value) | Self::Rect(value) => {
                value.iter().all(|item| item.is_finite())
            }
            Self::List(value) => value.values.iter().all(Self::is_finite),
            Self::Map(value) => value.values.values().all(Self::is_finite),
            Self::Opaque(value) => opaque_value_is_finite(value),
            Self::Bool(_)
            | Self::I64(_)
            | Self::U64(_)
            | Self::String(_)
            | Self::Enum(_)
            | Self::Flags(_)
            | Self::Asset(_)
            | Self::Graph(_)
            | Self::Node(_)
            | Self::Variable(_) => true,
        }
    }
}

pub(crate) fn opaque_value_is_finite(value: &toml::Value) -> bool {
    match value {
        toml::Value::Float(value) => value.is_finite(),
        toml::Value::Array(values) => values.iter().all(opaque_value_is_finite),
        toml::Value::Table(values) => values.values().all(opaque_value_is_finite),
        toml::Value::String(_)
        | toml::Value::Integer(_)
        | toml::Value::Boolean(_)
        | toml::Value::Datetime(_) => true,
    }
}
