use acacia_rhi::{
    BufferBindingType, ShaderAbiEntry, StorageTextureAccess, TextureFormat, TextureViewDimension,
};

use crate::VulkanEntryPointExtension;

use super::shader_interfaces::ShaderEntryInterface;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone)]
pub(super) struct NativeShaderEntry {
    pub abi: ShaderAbiEntry<VulkanEntryPointExtension>,
    pub bindings: Vec<ShaderBinding>,
    pub sampling_pairs: Vec<ShaderSamplingPair>,
    pub interface: ShaderEntryInterface,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShaderBinding {
    pub key: ShaderBindingKey,
    pub array: ShaderBindingArray,
    pub ty: ShaderBindingType,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ShaderBindingKey {
    pub descriptor_set: u32,
    pub binding: u32,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShaderBindingArray {
    None,
    Fixed(u32),
    Runtime,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShaderBindingType {
    Buffer {
        ty: BufferBindingType,
        minimum_size: u64,
    },
    Sampler {
        comparison: bool,
    },
    Texture {
        class: ShaderTextureClass,
        view_dimension: TextureViewDimension,
        multisampled: bool,
    },
    StorageTexture {
        access: StorageTextureAccess,
        format: TextureFormat,
        view_dimension: TextureViewDimension,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShaderTextureClass {
    Float,
    Sint,
    Uint,
    Depth,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ShaderSamplingPair {
    pub texture: ShaderBindingKey,
    pub sampler: ShaderBindingKey,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct VulkanEntryReflection {
    pub bindings: Vec<ShaderBinding>,
    pub sampling_pairs: Vec<ShaderSamplingPair>,
    pub interface: ShaderEntryInterface,
}

#[cfg(any(feature = "authoring", test))]
#[path = "shader_reflection/authoring.rs"]
mod authoring;
#[cfg(any(feature = "authoring", test))]
pub use authoring::bake_ash_shader_reflection;
