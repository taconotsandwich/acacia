//! What a Shader Subgraph's import publishes: the interface a Subgraph node
//! using it shows. Graphs using a subgraph read its source, not this asset.

use acacia_core::{Asset, AssetRef, Resource};
use acacia_image::Texture;
use acacia_shader::{
    ShaderGraphValue, ShaderSubgraphInterface, ShaderSubgraphPort,
    ShaderSubgraphPortDefault as SourceSubgraphPortDefault, ShaderSubgraphValueType as SourceSubgraphValueType,
};
use serde::{Deserialize, Serialize};

/// Supported schema version of published `ShaderSubgraph` assets.
pub const SHADER_SUBGRAPH_SCHEMA: u32 = 0;

fn shader_subgraph_schema() -> u32 {
    SHADER_SUBGRAPH_SCHEMA
}

/// Failure decoding a published `ShaderSubgraph` asset payload.
#[derive(Debug, thiserror::Error)]
pub enum ShaderSubgraphDecodeError {
    #[error("invalid ShaderSubgraph binary payload: {0}")]
    Binary(#[from] acacia_binary::BinaryError),
    #[error("invalid ShaderSubgraph value: {0}")]
    Value(#[from] acacia_binary::ValueError),
    #[error("unsupported ShaderSubgraph schema version {version}; expected {expected}")]
    UnsupportedSchema { version: u32, expected: u32 },
}

/// A Shader Subgraph's inputs and outputs, in the order a Subgraph node
/// shows them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShaderSubgraph {
    #[serde(default = "shader_subgraph_schema")]
    pub schema: u32,
    #[serde(default)]
    pub inputs: Vec<ShaderSubgraphPortDescriptor>,
    #[serde(default)]
    pub outputs: Vec<ShaderSubgraphPortDescriptor>,
}

impl Default for ShaderSubgraph {
    fn default() -> Self {
        Self {
            schema: SHADER_SUBGRAPH_SCHEMA,
            inputs: Vec::new(),
            outputs: Vec::new(),
        }
    }
}

impl ShaderSubgraph {
    /// Decodes a published `ShaderSubgraph` binary payload and verifies its schema version.
    pub fn decode(bytes: &[u8]) -> Result<Self, ShaderSubgraphDecodeError> {
        let value = acacia_binary::binary_value::decode(bytes)?;
        let subgraph: Self = acacia_binary::from_value(value)?;
        if subgraph.schema != SHADER_SUBGRAPH_SCHEMA {
            return Err(ShaderSubgraphDecodeError::UnsupportedSchema {
                version: subgraph.schema,
                expected: SHADER_SUBGRAPH_SCHEMA,
            });
        }
        Ok(subgraph)
    }
}

impl Resource for ShaderSubgraph {}

impl Asset for ShaderSubgraph {
    const TYPE_NAME: &'static str = "acacia.material.shadersubgraph";
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShaderSubgraphPortDescriptor {
    pub name: String,
    pub value_type: ShaderSubgraphValueType,
    /// What the port reads when nothing connects to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<ShaderSubgraphPortDefault>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShaderSubgraphValueType {
    Float,
    Vec2,
    Vec3,
    Vec4,
    Color,
    Int,
    #[serde(rename = "uint")]
    UInt,
    Bool,
    #[serde(rename = "texture2d")]
    Texture2D,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ShaderSubgraphPortDefault {
    Float {
        value: f32,
    },
    Vec2 {
        value: [f32; 2],
    },
    Vec3 {
        value: [f32; 3],
    },
    Vec4 {
        value: [f32; 4],
    },
    Color {
        value: [f32; 4],
    },
    Int {
        value: i32,
    },
    #[serde(rename = "uint")]
    UInt {
        value: u32,
    },
    Bool {
        value: bool,
    },
    /// The mesh's first UV set.
    #[serde(rename = "vertex_uv0")]
    VertexUV0,
    #[serde(rename = "texture2d")]
    Texture2D {
        texture: AssetRef<Texture>,
    },
}

impl From<ShaderSubgraphInterface> for ShaderSubgraph {
    fn from(interface: ShaderSubgraphInterface) -> Self {
        let ports = |ports: Vec<ShaderSubgraphPort>| {
            ports
                .into_iter()
                .map(|port| ShaderSubgraphPortDescriptor {
                    name: port.name,
                    value_type: value_type(port.value_type),
                    default: port.default.map(port_default),
                })
                .collect()
        };
        Self {
            schema: SHADER_SUBGRAPH_SCHEMA,
            inputs: ports(interface.inputs),
            outputs: ports(interface.outputs),
        }
    }
}

fn value_type(value_type: SourceSubgraphValueType) -> ShaderSubgraphValueType {
    match value_type {
        SourceSubgraphValueType::Float => ShaderSubgraphValueType::Float,
        SourceSubgraphValueType::Vec2 => ShaderSubgraphValueType::Vec2,
        SourceSubgraphValueType::Vec3 => ShaderSubgraphValueType::Vec3,
        SourceSubgraphValueType::Vec4 => ShaderSubgraphValueType::Vec4,
        SourceSubgraphValueType::Color => ShaderSubgraphValueType::Color,
        SourceSubgraphValueType::Int => ShaderSubgraphValueType::Int,
        SourceSubgraphValueType::UInt => ShaderSubgraphValueType::UInt,
        SourceSubgraphValueType::Bool => ShaderSubgraphValueType::Bool,
        SourceSubgraphValueType::Texture2D => ShaderSubgraphValueType::Texture2D,
    }
}

fn port_default(default: SourceSubgraphPortDefault) -> ShaderSubgraphPortDefault {
    match default {
        SourceSubgraphPortDefault::Value(value) => match value {
            ShaderGraphValue::Float(value) => ShaderSubgraphPortDefault::Float { value },
            ShaderGraphValue::Vec2(value) => ShaderSubgraphPortDefault::Vec2 { value },
            ShaderGraphValue::Vec3(value) => ShaderSubgraphPortDefault::Vec3 { value },
            ShaderGraphValue::Vec4(value) => ShaderSubgraphPortDefault::Vec4 { value },
            ShaderGraphValue::Color(value) => ShaderSubgraphPortDefault::Color { value },
            ShaderGraphValue::Int(value) => ShaderSubgraphPortDefault::Int { value },
            ShaderGraphValue::UInt(value) => ShaderSubgraphPortDefault::UInt { value },
            ShaderGraphValue::Bool(value) => ShaderSubgraphPortDefault::Bool { value },
        },
        SourceSubgraphPortDefault::VertexUV0 => ShaderSubgraphPortDefault::VertexUV0,
        SourceSubgraphPortDefault::Texture2D(texture) => ShaderSubgraphPortDefault::Texture2D {
            texture: AssetRef::new(texture),
        },
    }
}
