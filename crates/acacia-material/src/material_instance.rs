use std::collections::BTreeMap;

use acacia_core::{Asset, AssetRef, Resource, TextureColorSpace};
use acacia_image::Texture;
use acacia_value::Value;
use serde::{Deserialize, Serialize};

use crate::MaterialShader;

pub const MATERIAL_INSTANCE_SCHEMA: u32 = 2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialInstanceDescriptor {
    pub schema: u32,
    pub shader: AssetRef<MaterialShader>,
    #[serde(default)]
    pub properties: BTreeMap<String, Value>,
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
    pub color_space: TextureColorSpace,
    pub texture: AssetRef<Texture>,
}

#[cfg(test)]
#[path = "tests/material_instance/mod.rs"]
mod tests;
