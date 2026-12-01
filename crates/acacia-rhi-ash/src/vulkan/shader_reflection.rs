#[cfg(any(feature = "authoring", test))]
use acacia_rhi::{BufferBindingType, ShaderTextureClass, StorageTextureAccess, TextureFormat, TextureViewDimension};
use acacia_rhi::{ShaderAbiEntry, ShaderBindingArray, ShaderBindingType};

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
