use acacia_core::{Asset, AssetRef, Resource};
use acacia_gpu::ShaderStages;
use acacia_image::Texture;
use acacia_shader::Shader;
use serde::{Deserialize, Serialize};

use crate::TextureSampler;

pub const MATERIAL_SHADER_SCHEMA: u32 = 1;
const PROJECT_MATERIAL_BINDING_DOMAIN: &[u8] = b"Acacia.ProjectMaterial:v1\0";

pub fn material_property_key(name: &str) -> u64 {
    xxhash_rust::xxh64::xxh64(name.as_bytes(), 0)
}

pub fn material_binding_signature(properties: &[MaterialProperty]) -> u64 {
    let mut schema = xxhash_rust::xxh64::Xxh64::new(0);
    schema.update(PROJECT_MATERIAL_BINDING_DOMAIN);
    for property in properties {
        schema.update(property.kind_name().as_bytes());
        schema.update(b":");
        schema.update(property.name().as_bytes());
        schema.update(&[0]);
    }
    schema.digest()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialShaderDescriptor {
    pub schema: u32,
    pub shader: AssetRef<Shader>,
    #[serde(default)]
    pub properties: Vec<MaterialPropertyDescriptor>,
    #[serde(default)]
    pub samplers: Vec<MaterialSamplerDescriptor>,
    pub passes: Vec<MaterialPassDescriptor>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MaterialPropertyDescriptor {
    Float {
        name: String,
        #[serde(default)]
        default: f32,
    },
    Vec2 {
        name: String,
        #[serde(default)]
        default: [f32; 2],
    },
    Vec3 {
        name: String,
        #[serde(default)]
        default: [f32; 3],
    },
    Vec4 {
        name: String,
        #[serde(default)]
        default: [f32; 4],
    },
    Color {
        name: String,
        #[serde(default)]
        default: [f32; 4],
    },
    Sint {
        name: String,
        #[serde(default)]
        default: i32,
    },
    Uint {
        name: String,
        #[serde(default)]
        default: u32,
    },
    Bool {
        name: String,
        #[serde(default)]
        default: bool,
    },
    Texture2d {
        name: String,
        sampler: String,
        #[serde(default)]
        color_space: MaterialTextureColorSpace,
        #[serde(default)]
        default: AssetRef<Texture>,
    },
}

impl MaterialPropertyDescriptor {
    pub fn name(&self) -> &str {
        match self {
            Self::Float { name, .. }
            | Self::Vec2 { name, .. }
            | Self::Vec3 { name, .. }
            | Self::Vec4 { name, .. }
            | Self::Color { name, .. }
            | Self::Sint { name, .. }
            | Self::Uint { name, .. }
            | Self::Bool { name, .. }
            | Self::Texture2d { name, .. } => name,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialTextureColorSpace {
    Srgb,
    #[default]
    Linear,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterialSamplerDescriptor {
    pub name: String,
    #[serde(default)]
    pub state: TextureSampler,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialPassDescriptor {
    pub name: String,
    #[serde(default)]
    pub phase: MaterialPassPhase,
    pub vertex_entry: String,
    #[serde(default)]
    pub fragment_entry: Option<String>,
    #[serde(default)]
    pub cull: MaterialCullMode,
    #[serde(default)]
    pub front_face: MaterialFrontFace,
    #[serde(default)]
    pub depth_compare: MaterialDepthCompare,
    #[serde(default)]
    pub depth_write: Option<bool>,
    #[serde(default)]
    pub blend: MaterialBlendMode,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialPassPhase {
    #[default]
    Opaque,
    Transparent,
    Shadow,
    DepthOnly,
}

impl MaterialPassPhase {
    pub fn default_depth_write(self) -> bool {
        !matches!(self, Self::Transparent)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialCullMode {
    None,
    Front,
    #[default]
    Back,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialFrontFace {
    #[default]
    CounterClockwise,
    Clockwise,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialDepthCompare {
    Never,
    Less,
    #[default]
    LessEqual,
    Equal,
    GreaterEqual,
    Greater,
    NotEqual,
    Always,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialBlendMode {
    #[default]
    Opaque,
    Alpha,
    Premultiplied,
    Additive,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialShader {
    pub shader: AssetRef<Shader>,
    pub abi_digest: [u8; 32],
    pub interface_digest: [u8; 32],
    pub descriptor_digest: [u8; 32],
    pub uniform_size: u32,
    pub uniform_visibility: ShaderStages,
    pub properties: Vec<MaterialProperty>,
    pub samplers: Vec<MaterialSampler>,
    pub passes: Vec<MaterialPass>,
}

impl Resource for MaterialShader {}

impl Asset for MaterialShader {
    const TYPE_NAME: &'static str = "acacia.material.materialshader";
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MaterialProperty {
    Float {
        name: String,
        offset: u32,
        default: f32,
    },
    Vec2 {
        name: String,
        offset: u32,
        default: [f32; 2],
    },
    Vec3 {
        name: String,
        offset: u32,
        default: [f32; 3],
    },
    Vec4 {
        name: String,
        offset: u32,
        default: [f32; 4],
    },
    Color {
        name: String,
        offset: u32,
        default: [f32; 4],
    },
    Sint {
        name: String,
        offset: u32,
        default: i32,
    },
    Uint {
        name: String,
        offset: u32,
        default: u32,
    },
    Bool {
        name: String,
        offset: u32,
        default: bool,
    },
    Texture2d {
        name: String,
        binding: u32,
        sampler_binding: u32,
        visibility: ShaderStages,
        color_space: MaterialTextureColorSpace,
        default: AssetRef<Texture>,
    },
}

impl MaterialProperty {
    pub fn name(&self) -> &str {
        match self {
            Self::Float { name, .. }
            | Self::Vec2 { name, .. }
            | Self::Vec3 { name, .. }
            | Self::Vec4 { name, .. }
            | Self::Color { name, .. }
            | Self::Sint { name, .. }
            | Self::Uint { name, .. }
            | Self::Bool { name, .. }
            | Self::Texture2d { name, .. } => name,
        }
    }

    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::Float { .. } => "float",
            Self::Vec2 { .. } => "vec2",
            Self::Vec3 { .. } => "vec3",
            Self::Vec4 { .. } => "vec4",
            Self::Color { .. } => "color",
            Self::Sint { .. } => "sint",
            Self::Uint { .. } => "uint",
            Self::Bool { .. } => "bool",
            Self::Texture2d { .. } => "texture2d",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterialSampler {
    pub name: String,
    pub binding: u32,
    pub visibility: ShaderStages,
    pub state: TextureSampler,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialPass {
    pub name: String,
    pub phase: MaterialPassPhase,
    pub vertex_entry: String,
    pub fragment_entry: Option<String>,
    pub cull: MaterialCullMode,
    pub front_face: MaterialFrontFace,
    pub depth_compare: MaterialDepthCompare,
    pub depth_write: bool,
    pub blend: MaterialBlendMode,
}

#[cfg(test)]
#[path = "tests/material_shader/mod.rs"]
mod tests;
