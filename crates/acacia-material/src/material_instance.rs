use std::collections::BTreeMap;

use acacia_core::{Asset, AssetRef, Resource};
use acacia_image::Texture;
use serde::{Deserialize, Serialize};

use crate::{MaterialShader, MaterialTextureColorSpace};

pub const MATERIAL_INSTANCE_SCHEMA: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialInstanceDescriptor {
    pub schema: u32,
    pub shader: AssetRef<MaterialShader>,
    #[serde(default)]
    pub properties: BTreeMap<String, MaterialPropertyValue>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MaterialNumber {
    Integer(i64),
    Float(f64),
}

impl MaterialNumber {
    pub fn as_f64(self) -> f64 {
        match self {
            Self::Integer(value) => value as f64,
            Self::Float(value) => value,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MaterialPropertyValue {
    Bool(bool),
    Integer(i64),
    Float(f64),
    Vector(Vec<MaterialNumber>),
    Texture2d(AssetRef<Texture>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialInstance {
    pub shader: AssetRef<MaterialShader>,
    pub shader_descriptor_digest: [u8; 32],
    pub value_digest: [u8; 32],
    pub uniform_words: Vec<u32>,
    pub textures: Vec<MaterialInstanceTexture>,
}

impl Resource for MaterialInstance {}

impl Asset for MaterialInstance {
    const TYPE_NAME: &'static str = "acacia.material.materialinstance";
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialInstanceTexture {
    pub name: String,
    pub binding: u32,
    pub sampler_binding: u32,
    pub color_space: MaterialTextureColorSpace,
    pub texture: AssetRef<Texture>,
}

#[cfg(test)]
#[path = "tests/material_instance/mod.rs"]
mod tests;
