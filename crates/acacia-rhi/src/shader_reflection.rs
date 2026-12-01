use serde::{Deserialize, Serialize};

use crate::{BufferBindingType, StorageTextureAccess, TextureFormat, TextureViewDimension};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShaderBindingArray {
    None,
    Fixed(u32),
    Runtime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShaderTextureClass {
    Float,
    Sint,
    Uint,
    Depth,
}
