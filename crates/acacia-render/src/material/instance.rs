use std::collections::BTreeMap;

use acacia_core::{Asset, AssetRef, Resource, TextureColorSpace};
use acacia_image::Texture;
use acacia_value::Value;
use serde::{Deserialize, Serialize};

use super::MaterialShader;

pub const MATERIAL_INSTANCE_SCHEMA: u32 = 0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialInstanceDescriptor {
    pub schema: u32,
    pub shader: AssetRef<MaterialShader>,
    #[serde(default)]
    pub properties: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialInstance {
    pub(crate) shader: AssetRef<MaterialShader>,
    pub(crate) shader_descriptor_digest: [u8; 32],
    pub(crate) value_digest: [u8; 32],
    pub(crate) uniform_words: Vec<u32>,
    pub(crate) textures: Vec<MaterialInstanceTexture>,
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
