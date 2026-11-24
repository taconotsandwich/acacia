//! What a Shader Subgraph's import publishes: the interface a Subgraph node
//! using it shows. Graphs using a subgraph read its source, not this asset.

use acacia_core::{Asset, AssetRef, Resource};
use acacia_image::Texture;
use acacia_shader::{
    ShaderGraphValue, ShaderSubgraphDefault, ShaderSubgraphInterface, ShaderSubgraphPort, ShaderSubgraphPortType,
};
use serde::{Deserialize, Serialize};

/// A Shader Subgraph's inputs and outputs, in the order a Subgraph node
/// shows them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ShaderSubgraph {
    #[serde(default)]
    pub inputs: Vec<ShaderSubgraphPortDescriptor>,
    #[serde(default)]
    pub outputs: Vec<ShaderSubgraphPortDescriptor>,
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
    #[serde(rename = "mesh_uv0")]
    MeshUV0,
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
            inputs: ports(interface.inputs),
            outputs: ports(interface.outputs),
        }
    }
}

fn value_type(value_type: ShaderSubgraphPortType) -> ShaderSubgraphValueType {
    match value_type {
        ShaderSubgraphPortType::Float => ShaderSubgraphValueType::Float,
        ShaderSubgraphPortType::Vec2 => ShaderSubgraphValueType::Vec2,
        ShaderSubgraphPortType::Vec3 => ShaderSubgraphValueType::Vec3,
        ShaderSubgraphPortType::Vec4 => ShaderSubgraphValueType::Vec4,
        ShaderSubgraphPortType::Color => ShaderSubgraphValueType::Color,
        ShaderSubgraphPortType::Int => ShaderSubgraphValueType::Int,
        ShaderSubgraphPortType::UInt => ShaderSubgraphValueType::UInt,
        ShaderSubgraphPortType::Bool => ShaderSubgraphValueType::Bool,
        ShaderSubgraphPortType::Texture2D => ShaderSubgraphValueType::Texture2D,
    }
}

fn port_default(default: ShaderSubgraphDefault) -> ShaderSubgraphPortDefault {
    match default {
        ShaderSubgraphDefault::Value(value) => match value {
            ShaderGraphValue::Float(value) => ShaderSubgraphPortDefault::Float { value },
            ShaderGraphValue::Vec2(value) => ShaderSubgraphPortDefault::Vec2 { value },
            ShaderGraphValue::Vec3(value) => ShaderSubgraphPortDefault::Vec3 { value },
            ShaderGraphValue::Vec4(value) => ShaderSubgraphPortDefault::Vec4 { value },
            ShaderGraphValue::Color(value) => ShaderSubgraphPortDefault::Color { value },
            ShaderGraphValue::Int(value) => ShaderSubgraphPortDefault::Int { value },
            ShaderGraphValue::UInt(value) => ShaderSubgraphPortDefault::UInt { value },
            ShaderGraphValue::Bool(value) => ShaderSubgraphPortDefault::Bool { value },
        },
        ShaderSubgraphDefault::VertexUV0 => ShaderSubgraphPortDefault::MeshUV0,
        ShaderSubgraphDefault::Texture2D(texture) => ShaderSubgraphPortDefault::Texture2D {
            texture: AssetRef::new(texture),
        },
    }
}
